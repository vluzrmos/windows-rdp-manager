use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result};
use gpui_kit::MouseButton;
use ironrdp_cfg::AudioMode;
use ironrdp_client::config::{ClipboardType, Config, ConfigBuilder, Destination, TransportKind};
use ironrdp_client::output_channel::output_channel;
use ironrdp_client::rdp::{RdpClient, RdpInputEvent, RdpInputSender, RdpOutputEvent};
use ironrdp_cliprdr::backend::{ClipboardMessage, ClipboardMessageProxy, CliprdrBackendFactory};
use ironrdp_cliprdr_native::WinClipboard;
use ironrdp_pdu::input::fast_path::{FastPathInputEvent, KeyboardFlags};
use ironrdp_pdu::input::mouse::{MousePdu, PointerFlags};
use ironrdp_pdu::rdp::capability_sets::MajorPlatformType;
use ironrdp_tls::{CertificateValidation, CertificateValidationCallback};
use smallvec::SmallVec;
use tokio::runtime::Runtime;
use tokio::sync::Notify;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumThreadWindows, GetMessageW, MSG, PostMessageW, PostThreadMessageW,
    TranslateMessage, WM_ACTIVATEAPP, WM_QUIT,
};
use windows::core::BOOL;

use crate::models::{RdpConnection, ScreenMode};
use crate::services::audio::SessionAudioControl;
use crate::services::certificate_trust::{CertificateTrust, UntrustedCertificate};
use crate::services::device_redirection;

static TOKIO_RUNTIME: OnceLock<Runtime> = OnceLock::new();

fn runtime() -> &'static Runtime {
    TOKIO_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("ironrdp-io")
            .build()
            .expect("Falha ao inicializar runtime Tokio para IronRDP")
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    Connecting,
    Connected,
    /// À espera da decisão do usuário; a senha não foi enviada a este servidor.
    UntrustedCertificate(Box<UntrustedCertificate>),
    Disconnected(String),
}

#[derive(Debug, Clone, Default)]
pub enum RemotePointerUpdate {
    #[default]
    Default,
    Hidden,
    Bitmap {
        width: u16,
        height: u16,
        hotspot_x: u16,
        hotspot_y: u16,
        rgba: Vec<u8>,
    },
}

#[derive(Debug)]
pub enum SessionEvent {
    Frame {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
    },
    Pointer(RemotePointerUpdate),
    /// A conexão foi recusada por causa do certificado. Em seguida vem `Disconnected`.
    UntrustedCertificate(Box<UntrustedCertificate>),
    Disconnected(String),
}

#[derive(Clone)]
pub struct IronRdpHandle {
    input_tx: RdpInputSender,
    abort_notify: Arc<Notify>,
}

impl IronRdpHandle {
    pub fn send_mouse_move(&self, x: u16, y: u16) {
        let mut events = SmallVec::new();
        events.push(FastPathInputEvent::MouseEvent(MousePdu {
            flags: PointerFlags::MOVE,
            number_of_wheel_rotation_units: 0,
            x_position: x,
            y_position: y,
        }));
        let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
    }

    pub fn send_mouse_button(&self, x: u16, y: u16, button: MouseButton, pressed: bool) {
        let Some(btn_flag) = mouse_button_to_pointer_flag(button) else {
            return;
        };
        let flags = if pressed {
            btn_flag | PointerFlags::DOWN
        } else {
            btn_flag
        };
        let mut events = SmallVec::new();
        events.push(FastPathInputEvent::MouseEvent(MousePdu {
            flags,
            number_of_wheel_rotation_units: 0,
            x_position: x,
            y_position: y,
        }));
        let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
    }

    pub fn send_mouse_wheel(&self, x: u16, y: u16, delta: i16, horizontal: bool) {
        if delta == 0 {
            return;
        }
        let clamped = delta.clamp(-256, 255);
        let mut flags = if horizontal {
            PointerFlags::HORIZONTAL_WHEEL
        } else {
            PointerFlags::VERTICAL_WHEEL
        };
        if clamped < 0 {
            flags |= PointerFlags::WHEEL_NEGATIVE;
        }
        let mut events = SmallVec::new();
        events.push(FastPathInputEvent::MouseEvent(MousePdu {
            flags,
            number_of_wheel_rotation_units: clamped,
            x_position: x,
            y_position: y,
        }));
        let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
    }

    pub fn send_key_scancode(&self, scancode: u8, extended: bool, pressed: bool) {
        let mut flags = KeyboardFlags::empty();
        if !pressed {
            flags |= KeyboardFlags::RELEASE;
        }
        if extended {
            flags |= KeyboardFlags::EXTENDED;
        }
        let mut events = SmallVec::new();
        events.push(FastPathInputEvent::KeyboardEvent(flags, scancode));
        let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
    }

    pub fn send_unicode(&self, code_unit: u16, pressed: bool) {
        let flags = if pressed {
            KeyboardFlags::empty()
        } else {
            KeyboardFlags::RELEASE
        };
        let mut events = SmallVec::new();
        events.push(FastPathInputEvent::UnicodeKeyboardEvent(flags, code_unit));
        let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
    }

    pub fn send_fastpath(&self, events: SmallVec<[FastPathInputEvent; 2]>) {
        if !events.is_empty() {
            let _ = self.input_tx.try_send(RdpInputEvent::FastPath(events));
        }
    }

    pub fn send_resize(&self, width: u16, height: u16, scale_factor: u32) {
        let w = clamp_even_dimension(width);
        let h = clamp_even_dimension(height);
        let _ = self.input_tx.try_send(RdpInputEvent::Resize {
            width: w,
            height: h,
            scale_factor: scale_factor.max(100),
            physical_size: None,
        });
    }

    pub fn disconnect(&self) {
        self.input_tx.request_graceful_close();
    }

    pub fn force_abort(&self) {
        self.input_tx.request_close();
        self.abort_notify.notify_waiters();
    }
}

pub fn clamp_even_dimension(val: u16) -> u16 {
    let clamped = val.clamp(200, 8192);
    clamped - (clamped % 2)
}

pub fn mouse_button_to_pointer_flag(button: MouseButton) -> Option<PointerFlags> {
    match button {
        MouseButton::Left => Some(PointerFlags::LEFT_BUTTON),
        MouseButton::Right => Some(PointerFlags::RIGHT_BUTTON),
        MouseButton::Middle => Some(PointerFlags::MIDDLE_BUTTON_OR_WHEEL),
        MouseButton::Navigate(_) => None,
    }
}

/// Resolve a resolução inicial da sessão com base no perfil RDP e no tamanho disponível na UI/monitor.
pub fn resolve_initial_desktop_size(conn: &RdpConnection, viewport_size: (u16, u16)) -> (u16, u16) {
    match conn.display.screen_mode {
        ScreenMode::Custom => {
            let w = conn.display.width.unwrap_or(1280).min(8192) as u16;
            let h = conn.display.height.unwrap_or(800).min(8192) as u16;
            (clamp_even_dimension(w), clamp_even_dimension(h))
        }
        ScreenMode::Fullscreen | ScreenMode::Windowed => {
            (clamp_even_dimension(viewport_size.0), clamp_even_dimension(viewport_size.1))
        }
    }
}

pub fn build_ironrdp_config(
    conn: &RdpConnection,
    password: &str,
    desktop_size: (u16, u16),
    audio: &SessionAudioControl,
    on_invalid_certificate: CertificateValidationCallback,
) -> Result<Config> {
    let host = conn.host.trim();
    if host.is_empty() {
        anyhow::bail!("Host do servidor RDP não informado");
    }

    let (width, height) = (
        clamp_even_dimension(desktop_size.0),
        clamp_even_dimension(desktop_size.1),
    );
    let client_name = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "WindowsRDPManager".to_string());

    let color_depth = match conn.display.color_depth.unwrap_or(32) {
        15 | 16 => 16,
        _ => 32,
    };

    let clipboard_mode = if conn.resources.redirect_clipboard {
        ClipboardType::Enable
    } else {
        ClipboardType::Disable
    };

    let audio_mode = match conn.resources.audio_mode {
        0 => AudioMode::RedirectToClient,
        1 => AudioMode::PlayOnServer,
        _ => AudioMode::Disabled,
    };

    let mut builder = ConfigBuilder::new()
        .with_destination(Destination::from_parts(host, conn.effective_port()))
        .with_username(conn.username.clone())
        .with_password(password.to_string())
        .with_client_build(19041)
        .with_client_dir(r"C:\Windows\System32")
        .with_client_name(client_name)
        .with_platform(MajorPlatformType::WINDOWS)
        .with_desktop_width(width)
        .with_desktop_height(height)
        .with_color_depth(color_depth)
        .with_autologon(true)
        .with_tls(true)
        .with_credssp(true)
        // O padrão do IronRDP aceita qualquer certificado. O callback também vale para o gateway.
        .with_certificate_validation(CertificateValidation::Strict)
        .with_certificate_validation_callback(on_invalid_certificate)
        .with_compression(false)
        .with_server_pointer(true)
        .with_pointer_software_rendering(false)
        .with_clipboard(clipboard_mode)
        .with_audio_mode(audio_mode)
        // Sempre anunciado, para o microfone poder ser ligado sem reconectar. Desligado, o servidor
        // recebe silêncio e o dispositivo local nem é aberto.
        .with_audio_capture(true)
        .with_audio_output_device(Some(audio.device_token()))
        .with_audio_input_device(Some(audio.device_token()))
        // Sem o canal RDPDR o Windows remoto não cria o dispositivo "Áudio Remoto" ("Nenhum
        // dispositivo de som"), mesmo sem unidades ou impressoras redirecionadas. O que é
        // compartilhado vem só de `device_redirection::backend_factory`; sem ela, nada é anunciado.
        .with_rdpdr(true);

    if let Some(domain) = conn.domain.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        builder = builder.with_domain(domain);
    }

    if let Some(gw) = &conn.gateway
        && gw.enabled
        && !gw.hostname.trim().is_empty()
    {
        let gw_user = gw
            .username
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .unwrap_or(&conn.username);
        builder = builder
            .with_transport(TransportKind::Gateway {
                endpoint: gw.hostname.trim().to_string(),
                prefer_direct: gw.usage_method == 2,
            })
            .with_gateway_username(gw_user)
            .with_gateway_password(password.to_string());
    }

    builder.build().context("Falha ao construir configuração IronRDP")
}

#[derive(Clone, Debug)]
struct SessionClipboardProxy {
    tx: RdpInputSender,
}

impl ClipboardMessageProxy for SessionClipboardProxy {
    fn send_clipboard_message(&self, message: ClipboardMessage) {
        let _ = self.tx.send_clipboard(message);
    }
}

unsafe extern "system" fn clear_clipboard_window_active(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_ACTIVATEAPP, WPARAM(0), LPARAM(0));
    }
    BOOL(1)
}

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn spawn_win_clipboard_thread(
    session_name: &str,
    input_tx: RdpInputSender,
) -> Result<(Box<dyn CliprdrBackendFactory + Send>, u32)> {
    let (ready_tx, ready_rx) =
        std::sync::mpsc::sync_channel::<Result<(Box<dyn CliprdrBackendFactory + Send>, u32)>>(1);

    std::thread::Builder::new()
        .name(format!("rdp-clipboard-{session_name}"))
        .spawn(move || {
            // `WinClipboard` requires an STA thread to call `OleInitialize`, which enables
            // putting `RemoteDataObject` on the clipboard so Explorer can paste remote files.
            let _com_guard = ComGuard(unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok()
            });
            let tid = unsafe { GetCurrentThreadId() };
            match WinClipboard::with_file_transfer(SessionClipboardProxy { tx: input_tx }, true) {
                Ok(win_cb) => {
                    // `WinClipboard` creates a hidden window on this background thread and
                    // initializes `window_is_active` from the foreground PID, which can stay
                    // `true` forever because this thread's hidden window never receives
                    // `WM_ACTIVATEAPP(WA_INACTIVE)` when focus changes on the host. Clear it
                    // immediately so Host -> RDP `WM_CLIPBOARDUPDATE` events are never dropped.
                    unsafe {
                        let _ = EnumThreadWindows(tid, Some(clear_clipboard_window_active), LPARAM(0));
                    }
                    let factory = win_cb.backend_factory();
                    if ready_tx.send(Ok((factory, tid))).is_err() {
                        return;
                    }
                    // Keep `win_cb` alive on this thread and pump its hidden HWND messages
                    // so `WM_CLIPBOARDUPDATE` and `WM_RENDERFORMAT` run without blocking `RdpClient::run()`.
                    let mut msg = MSG::default();
                    unsafe {
                        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    drop(win_cb);
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(anyhow::anyhow!(
                        "Falha ao inicializar WinClipboard: {err}"
                    )));
                }
            }
        })
        .context("Falha ao criar thread dedicada para clipboard RDP")?;

    ready_rx
        .recv()
        .context("Thread do clipboard RDP encerrou antes de inicializar")?
}

/// Decide sobre um certificado que a validação do Windows recusou.
///
/// O callback roda dentro do handshake e não pode esperar o usuário. Por isso recusa o certificado
/// desconhecido na hora e encerra a tentativa; se o usuário confiar nele, a sessão reconecta.
fn invalid_certificate_callback(
    conn: &RdpConnection,
    trust: &CertificateTrust,
    ui_tx: async_channel::Sender<SessionEvent>,
    abort_notify: Arc<Notify>,
) -> CertificateValidationCallback {
    let conn = conn.clone();
    let trust = trust.clone();
    Arc::new(move |certificate, endpoint, error| {
        let Some(untrusted) = trust.check(&conn, certificate, endpoint, error) else {
            return true;
        };
        let _ = ui_tx.try_send(SessionEvent::UntrustedCertificate(Box::new(untrusted)));
        // Sem isto, o IronRDP ainda tentaria outro caminho, como o gateway após a conexão direta.
        abort_notify.notify_one();
        false
    })
}

pub fn spawn_session(
    conn: &RdpConnection,
    password: &str,
    desktop_size: (u16, u16),
    audio: &SessionAudioControl,
    trust: &CertificateTrust,
) -> Result<(IronRdpHandle, async_channel::Receiver<SessionEvent>)> {
    super::ensure_tls_crypto_provider();
    let device_factory = device_redirection::backend_factory(&conn.resources)?;
    let (rdp_out_tx, mut rdp_out_rx) = output_channel(16);
    let (ui_tx, ui_rx) = async_channel::unbounded::<SessionEvent>();

    let abort_notify = Arc::new(Notify::new());
    let config = build_ironrdp_config(
        conn,
        password,
        desktop_size,
        audio,
        invalid_certificate_callback(conn, trust, ui_tx.clone(), Arc::clone(&abort_notify)),
    )?;
    let abort_for_thread = Arc::clone(&abort_notify);
    let (input_tx_ready, input_rx_ready) = std::sync::mpsc::sync_channel::<RdpInputSender>(1);
    let clipboard_enabled = conn.resources.redirect_clipboard;
    let session_name = conn.name.clone();

    std::thread::Builder::new()
        .name(format!("ironrdp-{session_name}"))
        .spawn(move || {
            let Ok(local_rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&local_rt, async move {
                let mut client = RdpClient::new(config, rdp_out_tx);
                let input_sender = client.input_sender();
                let clip_tid = if clipboard_enabled {
                    match spawn_win_clipboard_thread(&session_name, input_sender.clone()) {
                        Ok((factory, tid)) => {
                            client = client.with_cliprdr_backend_factory(factory);
                            Some(tid)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                };
                if let Some(factory) = device_factory {
                    client = client.with_rdpdr_backend_factory(Box::new(factory));
                }
                let _ = input_tx_ready.send(input_sender);
                tokio::select! {
                    _ = client.run() => {}
                    _ = abort_for_thread.notified() => {}
                }
                if let Some(tid) = clip_tid {
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
            });
        })
        .context("Falha ao criar thread dedicada para IronRDP")?;

    let input_tx = input_rx_ready
        .recv()
        .context("Thread IronRDP encerrou antes de inicializar o canal de entrada")?;

    let rt = runtime();

    rt.spawn(async move {
        let mut sent_disconnect = false;
        while let Some(evt) = rdp_out_rx.recv().await {
            match evt {
                RdpOutputEvent::Image {
                    buffer,
                    width,
                    height,
                } => {
                    let mut bgra = Vec::with_capacity(buffer.len() * 4);
                    for px in buffer {
                        bgra.extend_from_slice(&(px | 0xFF00_0000).to_le_bytes());
                    }
                    if ui_tx
                        .send(SessionEvent::Frame {
                            bgra,
                            width: u32::from(width.get()),
                            height: u32::from(height.get()),
                        })
                        .await
                        .is_err()
                    {
                        sent_disconnect = true;
                        break;
                    }
                }
                RdpOutputEvent::PointerDefault => {
                    if ui_tx
                        .send(SessionEvent::Pointer(RemotePointerUpdate::Default))
                        .await
                        .is_err()
                    {
                        sent_disconnect = true;
                        break;
                    }
                }
                RdpOutputEvent::PointerHidden => {
                    if ui_tx
                        .send(SessionEvent::Pointer(RemotePointerUpdate::Hidden))
                        .await
                        .is_err()
                    {
                        sent_disconnect = true;
                        break;
                    }
                }
                RdpOutputEvent::PointerBitmap(pointer) => {
                    let expected_len =
                        usize::from(pointer.width) * usize::from(pointer.height) * 4;
                    let update = if pointer.width == 0
                        || pointer.height == 0
                        || pointer.bitmap_data.len() < expected_len
                    {
                        RemotePointerUpdate::Hidden
                    } else {
                        RemotePointerUpdate::Bitmap {
                            width: pointer.width,
                            height: pointer.height,
                            hotspot_x: pointer.hotspot_x,
                            hotspot_y: pointer.hotspot_y,
                            rgba: pointer.bitmap_data.clone(),
                        }
                    };
                    if ui_tx.send(SessionEvent::Pointer(update)).await.is_err() {
                        sent_disconnect = true;
                        break;
                    }
                }
                RdpOutputEvent::ConnectionFailure(err) => {
                    let _ = ui_tx
                        .send(SessionEvent::Disconnected(format!(
                            "Falha na conexão: {}",
                            err.report()
                        )))
                        .await;
                    sent_disconnect = true;
                    break;
                }
                RdpOutputEvent::Terminated(Ok(reason)) => {
                    let _ = ui_tx
                        .send(SessionEvent::Disconnected(format!(
                            "Sessão encerrada ({reason:?})"
                        )))
                        .await;
                    sent_disconnect = true;
                    break;
                }
                RdpOutputEvent::Terminated(Err(err)) => {
                    let _ = ui_tx
                        .send(SessionEvent::Disconnected(format!(
                            "Conexão interrompida: {}",
                            err.report()
                        )))
                        .await;
                    sent_disconnect = true;
                    break;
                }
                _ => {}
            }
        }
        if !sent_disconnect {
            let _ = ui_tx
                .send(SessionEvent::Disconnected(
                    "Conexão RDP encerrada".to_string(),
                ))
                .await;
        }
    });

    Ok((
        IronRdpHandle {
            input_tx,
            abort_notify,
        },
        ui_rx,
    ))
}

/// Converte um `Keystroke` do GPUI (nome da tecla + eventual caractere digitado)
/// em eventos Fast-Path RDP (PS/2 Set-1 scancode ou evento Unicode para acentos/ABNT2).
pub fn keystroke_to_rdp_input(
    key: &str,
    key_char: Option<&str>,
    pressed: bool,
) -> SmallVec<[FastPathInputEvent; 2]> {
    let mut events = SmallVec::new();
    let kb_base = if pressed {
        KeyboardFlags::empty()
    } else {
        KeyboardFlags::RELEASE
    };

    if let Some((scancode, extended)) = key_name_to_ps2_scancode(key) {
        let mut flags = kb_base;
        if extended {
            flags |= KeyboardFlags::EXTENDED;
        }
        events.push(FastPathInputEvent::KeyboardEvent(flags, scancode));
        return events;
    }

    if let Some(ch_str) = key_char
        && !ch_str.is_empty()
    {
        for utf16_unit in ch_str.encode_utf16() {
            events.push(FastPathInputEvent::UnicodeKeyboardEvent(
                kb_base,
                utf16_unit,
            ));
        }
        return events;
    }

    if key.chars().count() == 1
        && let Some(ch) = key.chars().next()
        && !ch.is_ascii()
    {
        let mut buf = [0u16; 2];
        for unit in ch.encode_utf16(&mut buf).iter().copied() {
            events.push(FastPathInputEvent::UnicodeKeyboardEvent(kb_base, unit));
        }
    }

    events
}

fn key_name_to_ps2_scancode(key: &str) -> Option<(u8, bool)> {
    let lower = key.to_ascii_lowercase();
    let code = match lower.as_str() {
        "escape" => (0x01, false),
        "1" | "!" => (0x02, false),
        "2" | "@" => (0x03, false),
        "3" | "#" => (0x04, false),
        "4" | "$" => (0x05, false),
        "5" | "%" => (0x06, false),
        "6" | "^" => (0x07, false),
        "7" | "&" => (0x08, false),
        "8" | "*" => (0x09, false),
        "9" | "(" => (0x0A, false),
        "0" | ")" => (0x0B, false),
        "-" | "_" => (0x0C, false),
        "=" | "+" => (0x0D, false),
        "backspace" => (0x0E, false),
        "tab" => (0x0F, false),
        "q" => (0x10, false),
        "w" => (0x11, false),
        "e" => (0x12, false),
        "r" => (0x13, false),
        "t" => (0x14, false),
        "y" => (0x15, false),
        "u" => (0x16, false),
        "i" => (0x17, false),
        "o" => (0x18, false),
        "p" => (0x19, false),
        "[" | "{" => (0x1A, false),
        "]" | "}" => (0x1B, false),
        "enter" | "return" => (0x1C, false),
        "control" | "ctrl" => (0x1D, false),
        "a" => (0x1E, false),
        "s" => (0x1F, false),
        "d" => (0x20, false),
        "f" => (0x21, false),
        "g" => (0x22, false),
        "h" => (0x23, false),
        "j" => (0x24, false),
        "k" => (0x25, false),
        "l" => (0x26, false),
        ";" | ":" => (0x27, false),
        "'" | "\"" => (0x28, false),
        "`" | "~" => (0x29, false),
        "shift" => (0x2A, false),
        "\\" | "|" => (0x2B, false),
        "z" => (0x2C, false),
        "x" => (0x2D, false),
        "c" => (0x2E, false),
        "v" => (0x2F, false),
        "b" => (0x30, false),
        "n" => (0x31, false),
        "m" => (0x32, false),
        "," | "<" => (0x33, false),
        "." | ">" => (0x34, false),
        "/" | "?" => (0x35, false),
        "alt" => (0x38, false),
        "space" | " " => (0x39, false),
        "capslock" | "caps_lock" => (0x3A, false),
        "f1" => (0x3B, false),
        "f2" => (0x3C, false),
        "f3" => (0x3D, false),
        "f4" => (0x3E, false),
        "f5" => (0x3F, false),
        "f6" => (0x40, false),
        "f7" => (0x41, false),
        "f8" => (0x42, false),
        "f9" => (0x43, false),
        "f10" => (0x44, false),
        "f11" => (0x57, false),
        "f12" => (0x58, false),
        "numlock" | "num_lock" => (0x45, false),
        "scrolllock" | "scroll_lock" => (0x46, false),
        "home" => (0x47, true),
        "up" => (0x48, true),
        "pageup" | "page_up" => (0x49, true),
        "left" => (0x4B, true),
        "right" => (0x4D, true),
        "end" => (0x4F, true),
        "down" => (0x50, true),
        "pagedown" | "page_down" => (0x51, true),
        "insert" => (0x52, true),
        "delete" => (0x53, true),
        "platform" | "super" | "meta" | "win" => (0x5B, true),
        _ => return None,
    };
    Some(code)
}

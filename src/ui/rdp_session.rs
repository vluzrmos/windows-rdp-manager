use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle,
    FontWeight, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, RenderImage, Role, ScrollDelta, ScrollEvent,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, WeakEntity,
    Window, anchored, canvas, deferred, div, img, px, rgb,
};
use image::{Frame as ImageFrame, RgbaImage};
use zeroize::Zeroizing;

use crate::models::connection::{RdpConnection, ScalingMode};
use crate::platform::{AppEvent, keyboard_hook, remote_cursor, window_control};
use crate::services::audio::SessionAudioControl;
use crate::services::capture::{self, CaptureRegion, SessionRecorder};
use crate::services::certificate_trust::{CertificateTrust, UntrustedCertificate, trusted_since};
use crate::services::ironrdp_session::{
    IronRdpHandle, RemotePointerUpdate, SessionEvent, SessionStatus, clamp_even_dimension,
    keystroke_to_rdp_input, resolve_initial_desktop_size, spawn_session,
};
use crate::services::storage::StorageService;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, COMPACT_HEIGHT, CONTROL_HEIGHT, CONTROL_RADIUS, button, card, glyph, icon, title,
};

const MAX_STALE_FRAMES: usize = 8;
const ESTIMATED_PILL_WIDTH: f32 = 670.0;
const PILL_EDGE_MARGIN: f32 = 8.0;
const MIN_SELECTION_PX: f32 = 16.0;
const OVERLAY_WIDTH: f32 = 420.0;
const CERTIFICATE_CARD_WIDTH: f32 = 540.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMenuKind {
    Screenshot,
    Record,
    Scaling,
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureActionKind {
    Screenshot,
    Record,
}

#[derive(Debug, Clone, Copy)]
struct RegionSelectionState {
    action: CaptureActionKind,
    anchor_local: Option<(f32, f32)>,
    current_local: Option<(f32, f32)>,
}

/// GPUI entity that owns a live embedded IronRDP session, its decoded video frame,
/// input translation (mouse, keyboard, wheel, modifiers), and dynamic desktop resize.
pub struct RdpSession {
    pub conn: RdpConnection,
    pub password: Zeroizing<String>,
    pub status: SessionStatus,
    pub scaling_mode: ScalingMode,
    pub is_fullscreen: bool,
    pub is_detached: bool,

    pub current_frame: Option<Arc<RenderImage>>,
    pub frame_size: (u32, u32),
    last_frame_bgra: Option<Arc<Vec<u8>>>,
    frame_painted: bool,
    stale_frames: Vec<Arc<RenderImage>>,

    pub canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    painted_image_bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll_handle: ScrollHandle,
    pub handle: Option<IronRdpHandle>,
    /// Som e microfone; sobrevive às reconexões.
    audio: SessionAudioControl,
    /// Se a conexão atual foi aberta reproduzindo o som neste computador.
    sound_redirected: bool,
    volume_slider: Entity<SliderState>,
    _volume_subscription: Subscription,
    pub focus_handle: FocusHandle,
    pub app_tx: async_channel::Sender<AppEvent>,
    storage: Arc<StorageService>,
    certificate_trust: CertificateTrust,

    recorder: Option<SessionRecorder>,
    capture_notice: Option<(String, bool)>,
    capture_notice_gen: u64,
    pub open_menu: Option<SessionMenuKind>,
    region_selection: Option<RegionSelectionState>,

    last_modifiers: Modifiers,
    resize_gen: u64,
    base_desktop_size: (u16, u16),
    last_requested_size: (u16, u16),
    suppress_black_until: Option<Instant>,
    connection_gen: u64,
    pill_offset_x: f32,
    pill_drag_start: Option<(f32, f32)>,
    pill_width: Rc<Cell<f32>>,
    last_pointer: RemotePointerUpdate,
    current_hwnd: Option<isize>,
    viewport_hovered: bool,
    pill_hovered: bool,
}

impl Drop for RdpSession {
    fn drop(&mut self) {
        keyboard_hook::clear_capture_for_session(&self.conn.id);
        remote_cursor::clear_for_session(&self.conn.id);
    }
}

impl RdpSession {
    pub fn new(
        conn: RdpConnection,
        app_tx: async_channel::Sender<AppEvent>,
        storage: Arc<StorageService>,
        cx: &mut Context<Self>,
    ) -> Self {
        let scaling_mode = conn.display.effective_scaling_mode();
        let audio = SessionAudioControl::new(conn.resources.audio_capture);
        let sound_redirected = conn.resources.audio_mode == 0;
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(f32::from(audio.volume()))
        });
        let volume_subscription =
            cx.subscribe(&volume_slider, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                this.set_volume(value.end().round() as u8, cx);
            });
        Self {
            conn,
            password: Zeroizing::new(String::new()),
            status: SessionStatus::Connecting,
            scaling_mode,
            is_fullscreen: false,
            is_detached: false,
            current_frame: None,
            frame_size: (0, 0),
            last_frame_bgra: None,
            frame_painted: false,
            stale_frames: Vec::new(),
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            painted_image_bounds: Rc::new(Cell::new(Bounds::default())),
            scroll_handle: ScrollHandle::new(),
            handle: None,
            audio,
            sound_redirected,
            volume_slider,
            _volume_subscription: volume_subscription,
            focus_handle: cx.focus_handle(),
            app_tx,
            certificate_trust: CertificateTrust::new(storage.clone()),
            storage,
            recorder: None,
            capture_notice: None,
            capture_notice_gen: 0,
            open_menu: None,
            region_selection: None,
            last_modifiers: Modifiers::default(),
            resize_gen: 0,
            base_desktop_size: (0, 0),
            last_requested_size: (0, 0),
            suppress_black_until: None,
            connection_gen: 0,
            pill_offset_x: 0.0,
            pill_drag_start: None,
            pill_width: Rc::new(Cell::new(0.0)),
            last_pointer: RemotePointerUpdate::Default,
            current_hwnd: None,
            viewport_hovered: false,
            pill_hovered: false,
        }
    }

    pub fn set_password_and_connect(
        &mut self,
        password: String,
        initial_viewport: (u16, u16),
        cx: &mut Context<Self>,
    ) {
        self.password = Zeroizing::new(password);
        self.start_connect(initial_viewport, cx);
    }

    pub fn start_connect(&mut self, initial_viewport: (u16, u16), cx: &mut Context<Self>) {
        // Disconnect any previous handle before launching a new connection.
        if let Some(old) = self.handle.take() {
            old.disconnect();
        }

        self.connection_gen = self.connection_gen.wrapping_add(1);
        let conn_gen = self.connection_gen;

        let desktop_size = resolve_initial_desktop_size(&self.conn, initial_viewport);
        self.base_desktop_size = desktop_size;
        self.last_requested_size = desktop_size;
        self.suppress_black_until = None;
        self.status = SessionStatus::Connecting;
        self.last_modifiers = Modifiers::default();
        self.last_pointer = RemotePointerUpdate::Default;
        remote_cursor::clear_for_session(&self.conn.id);

        self.sound_redirected = self.conn.resources.audio_mode == 0;
        match spawn_session(
            &self.conn,
            &self.password,
            desktop_size,
            &self.audio,
            &self.certificate_trust,
        ) {
            Ok((handle, rx)) => {
                self.handle = Some(handle);
                cx.spawn(async move |this: WeakEntity<Self>, cx| {
                    while let Ok(evt) = rx.recv().await {
                        let still_valid = this.update(cx, |session, cx| {
                            if session.connection_gen != conn_gen {
                                return false;
                            }
                            session.handle_session_event(evt, cx);
                            true
                        });
                        match still_valid {
                            Ok(true) => {}
                            Ok(false) | Err(_) => break,
                        }
                    }
                })
                .detach();
            }
            Err(err) => {
                self.status = SessionStatus::Disconnected(format!("{err:#}"));
            }
        }
        cx.notify();
    }

    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        let viewport = self.current_viewport_or_default();
        self.start_connect(viewport, cx);
    }

    /// Aceita o certificado que interrompeu a conexão e conecta de novo. Com `remember`, os
    /// próximos acessos ao servidor não perguntam enquanto o certificado for o mesmo.
    pub fn accept_certificate(&mut self, remember: bool, cx: &mut Context<Self>) {
        let SessionStatus::UntrustedCertificate(certificate) = &self.status else {
            return;
        };
        let certificate = certificate.clone();
        let saved = remember.then(|| self.certificate_trust.trust(&certificate));
        if !matches!(saved, Some(Ok(()))) {
            self.certificate_trust.accept_once(&certificate);
        }
        if let Some(Err(err)) = saved {
            self.show_capture_notice(
                format!("O certificado vale só para esta sessão. Não foi possível guardá-lo: {err:#}"),
                true,
                cx,
            );
        }
        self.reconnect(cx);
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.stop_recording_if_active(cx);
        keyboard_hook::clear_capture_for_session(&self.conn.id);
        self.last_pointer = RemotePointerUpdate::Default;
        remote_cursor::clear_for_session(&self.conn.id);
        self.connection_gen = self.connection_gen.wrapping_add(1);
        if let Some(handle) = self.handle.take() {
            handle.disconnect();
        }
        self.status = SessionStatus::Disconnected("Desconectado pelo usuário".to_string());
        cx.notify();
    }

    pub fn sync_disconnect(&mut self) {
        self.recorder.take();
        keyboard_hook::clear_capture_for_session(&self.conn.id);
        self.last_pointer = RemotePointerUpdate::Default;
        remote_cursor::clear_for_session(&self.conn.id);
        self.connection_gen = self.connection_gen.wrapping_add(1);
        if let Some(handle) = self.handle.take() {
            handle.force_abort();
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recorder.is_some()
    }

    pub fn toggle_menu(&mut self, kind: SessionMenuKind, cx: &mut Context<Self>) {
        if kind == SessionMenuKind::Record && self.recorder.is_some() {
            self.open_menu = None;
            self.stop_recording_if_active(cx);
            return;
        }
        if self.open_menu == Some(kind) {
            self.open_menu = None;
        } else {
            self.open_menu = Some(kind);
        }
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.open_menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn begin_region_selection(&mut self, action: CaptureActionKind, cx: &mut Context<Self>) {
        self.open_menu = None;
        if self.last_frame_bgra.is_none() || self.frame_size.0 == 0 || self.frame_size.1 == 0 {
            self.show_capture_notice("Aguardando imagem da sessão...", true, cx);
            return;
        }
        keyboard_hook::clear_capture_for_session(&self.conn.id);
        self.region_selection = Some(RegionSelectionState {
            action,
            anchor_local: None,
            current_local: None,
        });
        self.sync_remote_cursor_to_hwnd(false);
        cx.notify();
    }

    pub fn cancel_region_selection(&mut self, cx: &mut Context<Self>) {
        if self.region_selection.take().is_some() {
            self.sync_remote_cursor_to_hwnd(false);
            cx.notify();
        }
    }

    fn show_capture_notice(&mut self, text: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.capture_notice_gen = self.capture_notice_gen.wrapping_add(1);
        let gen_id = self.capture_notice_gen;
        self.capture_notice = Some((text.into(), is_error));
        cx.notify();

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3200))
                .await;
            let _ = this.update(cx, |session, cx| {
                if session.capture_notice_gen == gen_id {
                    session.capture_notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Captura a tela inteira (ou sub-região) da sessão, salva PNG e copia para o clipboard.
    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        self.take_screenshot_with_region(None, cx);
    }

    pub fn take_screenshot_with_region(
        &mut self,
        region: Option<CaptureRegion>,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.region_selection = None;
        let Some(frame_bgra) = self.last_frame_bgra.clone() else {
            self.show_capture_notice("Aguardando imagem da sessão...", true, cx);
            return;
        };
        let (width, height) = self.frame_size;
        if width == 0 || height == 0 {
            self.show_capture_notice("Aguardando imagem da sessão...", true, cx);
            return;
        }
        let conn_name = self.conn.name.clone();
        let dir = capture::resolve_capture_dir(&self.storage.get_settings().capture_dir);

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    capture::save_screenshot_and_copy(
                        &frame_bgra,
                        width,
                        height,
                        region,
                        &conn_name,
                        &dir,
                    )
                })
                .await;
            let _ = this.update(cx, |session, cx| match res {
                Ok(path) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    session.show_capture_notice(
                        format!("Screenshot salvo ({name}) e copiado"),
                        false,
                        cx,
                    );
                }
                Err(err) => {
                    session.show_capture_notice(format!("Erro no screenshot: {err}"), true, cx);
                }
            });
        })
        .detach();
    }

    /// Inicia gravação de vídeo (.avi) de tela inteira ou sub-região no diretório configurado.
    pub fn start_recording_with_region(
        &mut self,
        region: Option<CaptureRegion>,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.region_selection = None;
        if self.recorder.is_some() {
            self.stop_recording_if_active(cx);
            return;
        }
        let Some(frame_bgra) = self.last_frame_bgra.clone() else {
            self.show_capture_notice("Aguardando imagem da sessão...", true, cx);
            return;
        };
        let (width, height) = self.frame_size;
        let conn_name = self.conn.name.clone();
        let dir = capture::resolve_capture_dir(&self.storage.get_settings().capture_dir);

        match SessionRecorder::start(frame_bgra, width, height, region, &conn_name, &dir) {
            Ok(rec) => {
                let name = rec
                    .path()
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.recorder = Some(rec);
                self.show_capture_notice(format!("Gravando: {name}"), false, cx);
            }
            Err(err) => {
                self.show_capture_notice(format!("Erro ao iniciar gravação: {err}"), true, cx);
            }
        }
    }

    pub fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        self.start_recording_with_region(None, cx);
    }

    fn stop_recording_if_active(&mut self, cx: &mut Context<Self>) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        cx.notify();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { rec.stop() })
                .await;
            let _ = this.update(cx, |session, cx| match res {
                Ok((path, _frames)) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    session.show_capture_notice(format!("Gravação salva: {name}"), false, cx);
                }
                Err(err) => {
                    session.show_capture_notice(
                        format!("Erro ao finalizar gravação: {err}"),
                        true,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Retorna `true` quando a renderização deve usar `ObjectFit::Contain` (sem barras de rolagem).
    /// No modo tela cheia, mantém sempre o ajuste proporcional/automático sem scrollbars.
    fn uses_fit_rendering(&self) -> bool {
        self.is_fullscreen || self.scaling_mode != ScalingMode::RealScale
    }

    pub fn set_scaling_mode(&mut self, mode: ScalingMode, cx: &mut Context<Self>) {
        let prev_mode = self.scaling_mode;
        self.open_menu = None;
        self.scaling_mode = mode;
        self.scroll_handle.set_offset(Point::default());
        // Cancela qualquer resize pendente do modo anterior.
        self.resize_gen = self.resize_gen.wrapping_add(1);

        if self.status == SessionStatus::Connected {
            match mode {
                ScalingMode::AutoResize => {
                    self.last_requested_size = (self.frame_size.0 as u16, self.frame_size.1 as u16);
                    let bounds = self.canvas_bounds.get();
                    let bw = f32::from(bounds.size.width).round().max(0.0) as u16;
                    let bh = f32::from(bounds.size.height).round().max(0.0) as u16;
                    self.send_remote_resize_now(bw, bh);
                }
                ScalingMode::RealScale | ScalingMode::FitWindow
                    if prev_mode == ScalingMode::AutoResize =>
                {
                    let (base_w, base_h) = self.base_desktop_size;
                    if base_w >= 320
                        && base_h >= 200
                        && (u32::from(base_w), u32::from(base_h)) != self.frame_size
                    {
                        self.last_requested_size =
                            (self.frame_size.0 as u16, self.frame_size.1 as u16);
                        self.send_remote_resize_now(base_w, base_h);
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }

    fn send_remote_resize_now(&mut self, raw_w: u16, raw_h: u16) {
        if !matches!(self.status, SessionStatus::Connected) || raw_w < 320 || raw_h < 200 {
            return;
        }
        let target = (clamp_even_dimension(raw_w), clamp_even_dimension(raw_h));
        if target == self.last_requested_size
            && (u32::from(target.0), u32::from(target.1)) == self.frame_size
        {
            return;
        }
        if let Some(handle) = &self.handle {
            self.last_requested_size = target;
            self.suppress_black_until = Some(Instant::now() + Duration::from_millis(1500));
            handle.send_resize(target.0, target.1, 100);
        }
    }

    fn schedule_remote_resize(&mut self, raw_w: u16, raw_h: u16, cx: &mut Context<Self>) {
        if self.scaling_mode != ScalingMode::AutoResize
            || !matches!(self.status, SessionStatus::Connected)
        {
            return;
        }
        if raw_w < 320 || raw_h < 200 {
            return;
        }
        let target = (clamp_even_dimension(raw_w), clamp_even_dimension(raw_h));
        if target == self.last_requested_size {
            return;
        }
        self.resize_gen = self.resize_gen.wrapping_add(1);
        let resize_token = self.resize_gen;
        let pending = target;

        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = this.update(cx, |session, _| {
                if session.resize_gen == resize_token
                    && session.scaling_mode == ScalingMode::AutoResize
                    && matches!(session.status, SessionStatus::Connected)
                    && let Some(handle) = &session.handle
                {
                    session.last_requested_size = pending;
                    session.suppress_black_until =
                        Some(Instant::now() + Duration::from_millis(1500));
                    handle.send_resize(pending.0, pending.1, 100);
                }
            });
        })
        .detach();
    }

    pub fn update_connection_metadata(&mut self, conn: RdpConnection, cx: &mut Context<Self>) {
        if conn.resources.audio_capture != self.conn.resources.audio_capture {
            self.audio.set_microphone_enabled(conn.resources.audio_capture);
        }
        self.conn = conn;
        cx.notify();
    }

    pub fn audio(&self) -> &SessionAudioControl {
        &self.audio
    }

    pub fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        if !self.sound_redirected {
            self.show_capture_notice(
                "Esta conexão não reproduz som neste computador. Mude em Editar > Recursos e reconecte.",
                true,
                cx,
            );
            return;
        }
        self.audio.set_muted(!self.audio.is_muted());
        cx.notify();
    }

    /// Ajusta o volume; mexer nele reativa o som.
    pub fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.audio.set_volume(volume);
        self.audio.set_muted(false);
        cx.notify();
    }

    pub fn toggle_microphone(&mut self, cx: &mut Context<Self>) {
        self.audio
            .set_microphone_enabled(!self.audio.is_microphone_enabled());
        cx.notify();
    }

    fn current_viewport_or_default(&self) -> (u16, u16) {
        let bounds = self.canvas_bounds.get();
        let bw = f32::from(bounds.size.width).round();
        let bh = f32::from(bounds.size.height).round();
        if bw >= 320.0 && bh >= 200.0 {
            (clamp_even_dimension(bw as u16), clamp_even_dimension(bh as u16))
        } else {
            (1280, 720)
        }
    }

    fn is_canvas_hovered(&self) -> bool {
        self.status == SessionStatus::Connected
            && self.viewport_hovered
            && !self.pill_hovered
            && self.pill_drag_start.is_none()
            && self.region_selection.is_none()
            && self.open_menu.is_none()
    }

    fn sync_remote_cursor_to_hwnd(&self, with_update: bool) {
        let Some(hwnd) = self.current_hwnd else {
            return;
        };
        let active_hover = self.is_canvas_hovered();
        let update = if with_update || active_hover {
            Some(&self.last_pointer)
        } else {
            None
        };
        remote_cursor::sync_cursor(hwnd, &self.conn.id, update, active_hover);
    }

    fn handle_session_event(&mut self, evt: SessionEvent, cx: &mut Context<Self>) {
        match evt {
            SessionEvent::Frame { bgra, width, height } => {
                // Durante a reativação de resize no RDP, o IronRDP recria o framebuffer zerado
                // (todo preto) antes do Windows redesenhar a área de trabalho. Mantemos o último
                // frame válido na tela até chegar conteúdo real ou expirar a janela de supressão.
                if let Some(until) = self.suppress_black_until {
                    if Instant::now() < until
                        && self.current_frame.is_some()
                        && is_nearly_black_frame(&bgra)
                    {
                        return;
                    }
                    if !is_nearly_black_frame(&bgra) || Instant::now() >= until {
                        self.suppress_black_until = None;
                    }
                }
                let raw_arc = Arc::new(bgra.clone());
                if let Some(rgba_img) = RgbaImage::from_raw(width, height, bgra) {
                    let render_img = Arc::new(RenderImage::new(smallvec::smallvec![
                        ImageFrame::new(rgba_img)
                    ]));
                    if let Some(prev) = self.current_frame.replace(render_img)
                        && self.frame_painted
                    {
                        if self.stale_frames.len() >= MAX_STALE_FRAMES {
                            self.stale_frames.remove(0);
                        }
                        self.stale_frames.push(prev);
                    }
                    self.last_frame_bgra = Some(Arc::clone(&raw_arc));
                    if let Some(rec) = &self.recorder {
                        rec.update_frame(raw_arc, width, height);
                    }
                    self.frame_painted = false;
                    self.frame_size = (width, height);
                    if matches!(self.status, SessionStatus::Connecting) {
                        self.status = SessionStatus::Connected;
                        self.sync_remote_cursor_to_hwnd(true);
                        if self.scaling_mode == ScalingMode::AutoResize {
                            self.last_requested_size = (width as u16, height as u16);
                            let bounds = self.canvas_bounds.get();
                            let bw = f32::from(bounds.size.width).round().max(0.0) as u16;
                            let bh = f32::from(bounds.size.height).round().max(0.0) as u16;
                            self.schedule_remote_resize(bw, bh, cx);
                        }
                    }
                    cx.notify();
                }
            }
            SessionEvent::Pointer(ptr_update) => {
                self.last_pointer = ptr_update;
                self.sync_remote_cursor_to_hwnd(true);
            }
            SessionEvent::UntrustedCertificate(certificate) => {
                self.stop_recording_if_active(cx);
                // O `Disconnected` que vem em seguida não deve substituir a pergunta.
                self.connection_gen = self.connection_gen.wrapping_add(1);
                self.handle = None;
                self.last_pointer = RemotePointerUpdate::Default;
                remote_cursor::clear_for_session(&self.conn.id);
                self.status = SessionStatus::UntrustedCertificate(certificate);
                cx.notify();
            }
            SessionEvent::Disconnected(reason) => {
                self.stop_recording_if_active(cx);
                self.handle = None;
                self.last_pointer = RemotePointerUpdate::Default;
                remote_cursor::clear_for_session(&self.conn.id);
                self.status = SessionStatus::Disconnected(reason);
                cx.notify();
            }
        }
    }

    fn map_to_remote(&self, pos: Point<Pixels>) -> Option<(u16, u16)> {
        let (fw_u32, fh_u32) = self.frame_size;
        if fw_u32 == 0 || fh_u32 == 0 {
            return None;
        }
        let fw = fw_u32 as f32;
        let fh = fh_u32 as f32;

        let painted = self.painted_image_bounds.get();
        let pw = f32::from(painted.size.width);
        let ph = f32::from(painted.size.height);
        if pw > 0.0 && ph > 0.0 {
            let rx = ((f32::from(pos.x) - f32::from(painted.origin.x)) * (fw / pw))
                .round()
                .clamp(0.0, fw - 1.0) as u16;
            let ry = ((f32::from(pos.y) - f32::from(painted.origin.y)) * (fh / ph))
                .round()
                .clamp(0.0, fh - 1.0) as u16;
            return Some((rx, ry));
        }

        let (scale, off_x, off_y, _, _) = self.viewport_image_layout()?;
        let bounds = self.canvas_bounds.get();
        let local_x = f32::from(pos.x) - f32::from(bounds.origin.x);
        let local_y = f32::from(pos.y) - f32::from(bounds.origin.y);

        let rx = ((local_x - off_x) / scale).round().clamp(0.0, fw - 1.0) as u16;
        let ry = ((local_y - off_y) / scale).round().clamp(0.0, fh - 1.0) as u16;
        Some((rx, ry))
    }

    fn viewport_image_layout(&self) -> Option<(f32, f32, f32, f32, f32)> {
        let (fw_u32, fh_u32) = self.frame_size;
        if fw_u32 == 0 || fh_u32 == 0 {
            return None;
        }
        let bounds = self.canvas_bounds.get();
        let bw = f32::from(bounds.size.width);
        let bh = f32::from(bounds.size.height);
        if bw <= 0.0 || bh <= 0.0 {
            return None;
        }
        let fw = fw_u32 as f32;
        let fh = fh_u32 as f32;

        let painted = self.painted_image_bounds.get();
        let pw = f32::from(painted.size.width);
        let ph = f32::from(painted.size.height);
        if pw > 0.0 && ph > 0.0 {
            let scale = pw / fw;
            if scale <= 0.0 {
                return None;
            }
            let off_x = f32::from(painted.origin.x) - f32::from(bounds.origin.x);
            let off_y = f32::from(painted.origin.y) - f32::from(bounds.origin.y);
            return Some((scale, off_x, off_y, bw, bh));
        }

        if self.uses_fit_rendering() {
            let scale = (bw / fw).min(bh / fh);
            if scale <= 0.0 {
                return None;
            }
            let render_w = fw * scale;
            let render_h = fh * scale;
            let off_x = (bw - render_w) * 0.5;
            let off_y = (bh - render_h) * 0.5;
            Some((scale, off_x, off_y, bw, bh))
        } else {
            let scroll = self.scroll_handle.offset();
            let off_x = if bw > fw {
                (bw - fw) * 0.5
            } else {
                f32::from(scroll.x)
            };
            let off_y = if bh > fh {
                (bh - fh) * 0.5
            } else {
                f32::from(scroll.y)
            };
            Some((1.0, off_x, off_y, bw, bh))
        }
    }

    fn viewport_local_to_remote_region(
        &self,
        a: (f32, f32),
        b: (f32, f32),
    ) -> Option<CaptureRegion> {
        let (scale, off_x, off_y, _, _) = self.viewport_image_layout()?;
        let (fw_u32, fh_u32) = self.frame_size;
        let fw = fw_u32 as f32;
        let fh = fh_u32 as f32;

        let x0 = ((a.0.min(b.0) - off_x) / scale).floor().clamp(0.0, fw);
        let y0 = ((a.1.min(b.1) - off_y) / scale).floor().clamp(0.0, fh);
        let x1 = ((a.0.max(b.0) - off_x) / scale).ceil().clamp(0.0, fw);
        let y1 = ((a.1.max(b.1) - off_y) / scale).ceil().clamp(0.0, fh);

        let w = (x1 - x0).round() as u32;
        let h = (y1 - y0).round() as u32;
        if w < 8 || h < 8 {
            return None;
        }
        CaptureRegion {
            x: x0 as u32,
            y: y0 as u32,
            width: w,
            height: h,
        }
        .clamped(fw_u32, fh_u32)
    }

    fn remote_region_to_viewport_rect(&self, region: CaptureRegion) -> Option<(f32, f32, f32, f32)> {
        let (scale, off_x, off_y, _, _) = self.viewport_image_layout()?;
        let left = off_x + (region.x as f32) * scale;
        let top = off_y + (region.y as f32) * scale;
        let width = (region.width as f32) * scale;
        let height = (region.height as f32) * scale;
        Some((left, top, width, height))
    }

    fn window_pos_to_viewport_local(&self, pos: Point<Pixels>) -> (f32, f32) {
        let bounds = self.canvas_bounds.get();
        let bw = f32::from(bounds.size.width).max(0.0);
        let bh = f32::from(bounds.size.height).max(0.0);
        let lx = (f32::from(pos.x) - f32::from(bounds.origin.x)).clamp(0.0, bw);
        let ly = (f32::from(pos.y) - f32::from(bounds.origin.y)).clamp(0.0, bh);
        (lx, ly)
    }

    fn release_held_modifiers(&mut self) {
        let Some(handle) = &self.handle else {
            self.last_modifiers = Modifiers::default();
            return;
        };
        if self.last_modifiers.control {
            handle.send_key_scancode(0x1D, false, false);
        }
        if self.last_modifiers.alt {
            handle.send_key_scancode(0x38, false, false);
        }
        if self.last_modifiers.shift {
            handle.send_key_scancode(0x2A, false, false);
        }
        if self.last_modifiers.platform {
            handle.send_key_scancode(0x5B, true, false);
        }
        self.last_modifiers = Modifiers::default();
    }

    fn max_pill_offset(&self) -> f32 {
        let viewport_w = f32::from(self.canvas_bounds.get().size.width);
        let measured = self.pill_width.get();
        let pill_w = if measured > 1.0 {
            measured
        } else {
            ESTIMATED_PILL_WIDTH
        };
        ((viewport_w - pill_w) * 0.5 - PILL_EDGE_MARGIN).max(0.0)
    }

    fn handle_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((start_mouse_x, start_offset_x)) = self.pill_drag_start {
            let delta = f32::from(event.position.x) - start_mouse_x;
            let max_off = self.max_pill_offset();
            self.pill_offset_x = (start_offset_x + delta).clamp(-max_off, max_off);
            cx.notify();
            return;
        }
        if self.region_selection.is_some() {
            let local = self.window_pos_to_viewport_local(event.position);
            if let Some(sel) = &mut self.region_selection
                && sel.anchor_local.is_some()
            {
                sel.current_local = Some(local);
                cx.notify();
            }
            return;
        }
        if self.open_menu.is_some() {
            return;
        }
        let Some(handle) = &self.handle else { return };
        if let Some((x, y)) = self.map_to_remote(event.position) {
            handle.send_mouse_move(x, y);
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if self.open_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.region_selection.is_some() {
            if event.button == MouseButton::Right {
                self.cancel_region_selection(cx);
            } else if event.button == MouseButton::Left {
                let local = self.window_pos_to_viewport_local(event.position);
                if let Some(sel) = &mut self.region_selection {
                    sel.anchor_local = Some(local);
                    sel.current_local = Some(local);
                }
                cx.notify();
            }
            return;
        }
        if let Some(handle) = &self.handle
            && let Some(hwnd) = window_control::hwnd_from_window(window)
            && !matches!(self.status, SessionStatus::Disconnected(_))
        {
            keyboard_hook::set_active_capture(
                self.conn.id.clone(),
                hwnd,
                handle.clone(),
                self.app_tx.clone(),
            );
        }
        let Some(handle) = &self.handle else { return };
        if let Some((x, y)) = self.map_to_remote(event.position) {
            handle.send_mouse_button(x, y, event.button, true);
        }
    }

    fn handle_mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.pill_drag_start.is_some() {
            if event.button == MouseButton::Left {
                self.pill_drag_start = None;
                self.sync_remote_cursor_to_hwnd(false);
            }
            return;
        }
        if self.region_selection.is_some() {
            if event.button == MouseButton::Left {
                let end_local = self.window_pos_to_viewport_local(event.position);
                let sel_snapshot = self.region_selection;
                if let Some(sel) = sel_snapshot
                    && let Some(anchor) = sel.anchor_local
                {
                    let dx = (end_local.0 - anchor.0).abs();
                    let dy = (end_local.1 - anchor.1).abs();
                    if dx >= MIN_SELECTION_PX && dy >= MIN_SELECTION_PX {
                        if let Some(region) = self.viewport_local_to_remote_region(anchor, end_local) {
                            match sel.action {
                                CaptureActionKind::Screenshot => {
                                    self.take_screenshot_with_region(Some(region), cx);
                                }
                                CaptureActionKind::Record => {
                                    self.start_recording_with_region(Some(region), cx);
                                }
                            }
                            return;
                        }
                    }
                    // Arrasto muito pequeno: limpa seleção parcial e mantém modo ativo
                    if let Some(cur) = &mut self.region_selection {
                        cur.anchor_local = None;
                        cur.current_local = None;
                    }
                    cx.notify();
                }
            }
            return;
        }
        let Some(handle) = &self.handle else { return };
        if let Some((x, y)) = self.map_to_remote(event.position) {
            handle.send_mouse_button(x, y, event.button, false);
        }
    }

    fn handle_scroll_wheel(&self, event: &ScrollEvent) {
        if self.region_selection.is_some() || self.open_menu.is_some() {
            return;
        }
        let Some(handle) = &self.handle else { return };
        let Some((x, y)) = self.map_to_remote(event.position) else {
            return;
        };
        let (dx, dy) = match event.delta {
            ScrollDelta::Lines(pt) => ((pt.x * 120.0).round() as i16, (pt.y * 120.0).round() as i16),
            ScrollDelta::Pixels(pt) => {
                let px_x = f32::from(pt.x);
                let px_y = f32::from(pt.y);
                ((px_x * 4.0).round() as i16, (px_y * 4.0).round() as i16)
            }
        };
        if dy != 0 {
            handle.send_mouse_wheel(x, y, dy, false);
        }
        if dx != 0 {
            handle.send_mouse_wheel(x, y, dx, true);
        }
    }

    fn handle_modifiers_changed(&mut self, event: &ModifiersChangedEvent) {
        if keyboard_hook::is_capturing_session(&self.conn.id) {
            self.last_modifiers = event.modifiers;
            return;
        }
        let Some(handle) = &self.handle else {
            self.last_modifiers = event.modifiers;
            return;
        };
        let prev = self.last_modifiers;
        let next = event.modifiers;

        if prev.control != next.control {
            handle.send_key_scancode(0x1D, false, next.control);
        }
        if prev.alt != next.alt {
            handle.send_key_scancode(0x38, false, next.alt);
        }
        if prev.shift != next.shift {
            handle.send_key_scancode(0x2A, false, next.shift);
        }
        if prev.platform != next.platform {
            handle.send_key_scancode(0x5B, true, next.platform);
        }
        self.last_modifiers = next;
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key_lower = event.keystroke.key.to_ascii_lowercase();
        if key_lower == "escape" {
            if self.region_selection.is_some() {
                self.cancel_region_selection(cx);
                cx.stop_propagation();
                return;
            }
            if self.open_menu.is_some() {
                self.close_menu(cx);
                cx.stop_propagation();
                return;
            }
        }
        if self.region_selection.is_some() {
            cx.stop_propagation();
            return;
        }
        if keyboard_hook::is_capturing_session(&self.conn.id) {
            cx.stop_propagation();
            return;
        }

        // Intercept Ctrl+Alt+Break / Ctrl+Alt+Pause for fullscreen toggle.
        if event.keystroke.modifiers.control
            && event.keystroke.modifiers.alt
            && matches!(key_lower.as_str(), "pause" | "break")
        {
            self.release_held_modifiers();
            let _ = self
                .app_tx
                .try_send(AppEvent::ToggleSessionFullscreen(self.conn.id.clone()));
            cx.stop_propagation();
            return;
        }

        // Pure modifier transitions are owned by `handle_modifiers_changed` to avoid duplicates.
        if is_modifier_key_name(&key_lower) {
            return;
        }

        let Some(handle) = &self.handle else { return };
        let events = keystroke_to_rdp_input(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            true,
        );
        if !events.is_empty() {
            handle.send_fastpath(events);
        }
        cx.stop_propagation();
    }

    fn handle_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if keyboard_hook::is_capturing_session(&self.conn.id) {
            cx.stop_propagation();
            return;
        }
        let key_lower = event.keystroke.key.to_ascii_lowercase();
        if is_modifier_key_name(&key_lower) {
            return;
        }
        let Some(handle) = &self.handle else { return };
        let events = keystroke_to_rdp_input(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            false,
        );
        if !events.is_empty() {
            handle.send_fastpath(events);
        }
        cx.stop_propagation();
    }

    /// Volume e microfone. `prefix` distingue as barras em que eles aparecem.
    fn render_audio_controls(&self, prefix: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = |name: &str| SharedString::from(format!("{prefix}-{name}-{}", self.conn.id));
        let volume = self.audio.volume();
        let muted = self.audio.is_muted();
        let volume_glyph = if !self.sound_redirected || muted || volume == 0 {
            glyph::VOLUME_MUTED
        } else if volume < 50 {
            glyph::VOLUME_LOW
        } else {
            glyph::VOLUME_HIGH
        };
        let volume_tooltip = if !self.sound_redirected {
            "Som não redirecionado nesta conexão".to_string()
        } else if muted {
            "Som desativado".to_string()
        } else {
            format!("Volume: {volume}%")
        };
        let mic_on = self.audio.is_microphone_enabled();
        let menu_open = self.sound_redirected && self.open_menu == Some(SessionMenuKind::Volume);

        let slider = menu_open.then(|| {
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .text_sm()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Volume da sessão"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .child(format!("{volume}%")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(tool_button(
                            id("mute"),
                            volume_glyph,
                            if muted { "Ativar som" } else { "Desativar som" },
                            ToolTone::Normal,
                            p,
                            cx.listener(|this, _, _, cx| this.toggle_sound(cx)),
                        ))
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(&self.volume_slider)
                                    .accessibility_label("Volume da sessão"),
                            ),
                        ),
                )
                .into_any_element()
        });

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .flex_shrink_0()
            .child(tool_with_menu(
                tool_button(
                    id("volume"),
                    volume_glyph,
                    volume_tooltip,
                    ToolTone::active(menu_open),
                    p,
                    cx.listener(|this, _, _, cx| {
                        if this.sound_redirected {
                            this.toggle_menu(SessionMenuKind::Volume, cx);
                        } else {
                            // Avisa por que não há som.
                            this.toggle_sound(cx);
                        }
                    }),
                ),
                id("volume-menu"),
                270.,
                slider,
                p,
            ))
            .child(tool_button(
                id("mic"),
                if mic_on { glyph::MIC } else { glyph::MIC_OFF },
                if mic_on {
                    "Desativar microfone"
                } else {
                    "Ativar microfone"
                },
                ToolTone::active(mic_on),
                p,
                cx.listener(|this, _, _, cx| this.toggle_microphone(cx)),
            ))
            .into_any_element()
    }

    fn render_capture_tool(
        &self,
        prefix: &str,
        kind: CaptureActionKind,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_recording = self.is_recording();
        let (name, menu, tool_glyph, tooltip, tone, full_label, area_label) = match kind {
            CaptureActionKind::Screenshot => (
                "screenshot",
                SessionMenuKind::Screenshot,
                glyph::CAMERA,
                "Capturar tela (PNG + área de transferência)",
                ToolTone::Normal,
                "Capturar tela inteira",
                "Capturar área...",
            ),
            CaptureActionKind::Record if is_recording => (
                "record",
                SessionMenuKind::Record,
                glyph::STOP,
                "Parar gravação",
                ToolTone::Danger,
                "",
                "",
            ),
            CaptureActionKind::Record => (
                "record",
                SessionMenuKind::Record,
                glyph::VIDEO,
                "Gravar vídeo",
                ToolTone::Normal,
                "Gravar tela inteira",
                "Gravar área...",
            ),
        };
        let id = |suffix: &str| {
            SharedString::from(format!("{prefix}-{name}{suffix}-{}", self.conn.id))
        };
        let menu_open = self.open_menu == Some(menu)
            && !(kind == CaptureActionKind::Record && is_recording);

        let items = menu_open.then(|| {
            menu_items(vec![
                tool_menu_item(
                    id("-full"),
                    glyph::MONITOR,
                    full_label,
                    None,
                    false,
                    p,
                    cx.listener(move |this, _, _, cx| this.capture(kind, cx)),
                ),
                tool_menu_item(
                    id("-area"),
                    glyph::CROP,
                    area_label,
                    None,
                    false,
                    p,
                    cx.listener(move |this, _, _, cx| this.begin_region_selection(kind, cx)),
                ),
            ])
        });
        tool_with_menu(
            tool_button(
                id(""),
                tool_glyph,
                tooltip,
                if menu_open { ToolTone::Active } else { tone },
                p,
                cx.listener(move |this, _, _, cx| this.toggle_menu(menu, cx)),
            ),
            id("-menu"),
            220.,
            items,
            p,
        )
    }

    /// Captura ou grava a sessão inteira.
    fn capture(&mut self, kind: CaptureActionKind, cx: &mut Context<Self>) {
        match kind {
            CaptureActionKind::Screenshot => self.take_screenshot_with_region(None, cx),
            CaptureActionKind::Record => self.start_recording_with_region(None, cx),
        }
    }

    fn render_scaling_tool(&self, prefix: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = |suffix: &str| {
            SharedString::from(format!("{prefix}-scaling{suffix}-{}", self.conn.id))
        };
        let current = self.scaling_mode;
        let menu_open = self.open_menu == Some(SessionMenuKind::Scaling);
        let items = menu_open.then(|| {
            menu_items(
                ScalingMode::ALL
                    .iter()
                    .map(|&mode| {
                        tool_menu_item(
                            id(mode.label()),
                            match mode {
                                ScalingMode::RealScale => glyph::MONITOR,
                                ScalingMode::FitWindow => glyph::FIT,
                                ScalingMode::AutoResize => glyph::SYNC,
                            },
                            mode.label(),
                            Some(mode.description()),
                            mode == current,
                            p,
                            cx.listener(move |this, _, _, cx| this.set_scaling_mode(mode, cx)),
                        )
                    })
                    .collect(),
            )
        });
        tool_with_menu(
            tool_button(
                id(""),
                glyph::FIT,
                format!("Escala: {}", current.label()),
                ToolTone::active(menu_open),
                p,
                cx.listener(|this, _, _, cx| this.toggle_menu(SessionMenuKind::Scaling, cx)),
            ),
            id("-menu"),
            220.,
            items,
            p,
        )
    }

    /// Ferramentas que agem sobre a sessão, iguais na aba, na janela separada e na tela cheia.
    pub fn render_tools(&self, prefix: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let is_disconnected = matches!(self.status, SessionStatus::Disconnected(_));
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .flex_shrink_0()
            .child(self.render_audio_controls(prefix, &p, cx))
            .child(tool_separator(&p))
            .child(self.render_capture_tool(prefix, CaptureActionKind::Screenshot, &p, cx))
            .child(self.render_capture_tool(prefix, CaptureActionKind::Record, &p, cx))
            .child(self.render_scaling_tool(prefix, &p, cx))
            .child(tool_separator(&p))
            .when(is_disconnected, |el| {
                el.child(tool_button(
                    SharedString::from(format!("{prefix}-reconnect-{}", self.conn.id)),
                    glyph::REFRESH,
                    "Reconectar",
                    ToolTone::Normal,
                    &p,
                    cx.listener(|this, _, _, cx| this.reconnect(cx)),
                ))
            })
            .into_any_element()
    }

    /// Botões da sessão encaixada, exibidos na barra de título do app.
    /// Desacoplar e fechar ficam na própria aba.
    pub fn render_docked_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let id = self.conn.id.clone();
        let tx = self.app_tx.clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .flex_shrink_0()
            .child(self.render_tools("tab", cx))
            .child(tool_button(
                SharedString::from(format!("fullscreen-{id}")),
                glyph::FULLSCREEN,
                "Tela cheia",
                ToolTone::Normal,
                &p,
                move |_, _, _| {
                    let _ = tx.try_send(AppEvent::ToggleSessionFullscreen(id.clone()));
                },
            ))
            .into_any_element()
    }

    fn render_fullscreen_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let conn_id = self.conn.id.clone();
        let is_detached = self.is_detached;
        let p = theme::palette(cx);
        let (dot_color, _) = status_badge_info(&self.status, self.frame_size, &p);
        let addr_label = format!("{}:{}", self.conn.host, self.conn.port);
        let tx_fs = self.app_tx.clone();
        let tx_dock = self.app_tx.clone();
        let tx_close = self.app_tx.clone();
        let id_fs = conn_id.clone();
        let id_dock = conn_id.clone();
        let id_min = conn_id.clone();
        let id_close = conn_id.clone();

        let max_off = self.max_pill_offset();
        let clamped_offset = if max_off > 0.0 {
            self.pill_offset_x.clamp(-max_off, max_off)
        } else {
            0.0
        };
        let is_dragging = self.pill_drag_start.is_some();
        let pill_w_cell = self.pill_width.clone();
        let pill_width_tracker = canvas(
            move |bounds, _, _| {
                pill_w_cell.set(f32::from(bounds.size.width));
            },
            |_, _, _, _| {},
        )
        .size_full();

        div()
            .id(SharedString::from(format!("fs-pill-{conn_id}")))
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id(SharedString::from(format!("fs-pill-body-{conn_id}")))
                    .relative()
                    .left(px(clamped_offset))
                    .when(!is_dragging && self.open_menu.is_none(), |el| {
                        el.opacity(0.85).hover(|s| s.opacity(1.0))
                    })
                    .h(px(36.))
                    .pl(px(12.))
                    .pr(px(4.))
                    .rounded_b(px(8.))
                    .bg(p.flyout)
                    .text_color(p.text)
                    .border_1()
                    .border_color(p.stroke)
                    .shadow_lg()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .on_hover(cx.listener(|this, hovered: &bool, window, _| {
                        this.current_hwnd = window_control::hwnd_from_window(window);
                        this.pill_hovered = *hovered;
                        this.sync_remote_cursor_to_hwnd(false);
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(pill_width_tracker),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("fs-drag-{conn_id}")))
                            .h_full()
                            .pr(px(6.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(7.))
                            .cursor(gpui_kit::CursorStyle::OpenHand)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    this.current_hwnd = window_control::hwnd_from_window(window);
                                    let max_off = this.max_pill_offset();
                                    this.pill_offset_x = this.pill_offset_x.clamp(-max_off, max_off);
                                    this.pill_drag_start = Some((
                                        f32::from(event.position.x),
                                        this.pill_offset_x,
                                    ));
                                    this.sync_remote_cursor_to_hwnd(false);
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(dot_color)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .whitespace_nowrap()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.conn.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .whitespace_nowrap()
                                    .text_color(p.muted)
                                    .child(addr_label),
                            ),
                    )
                    .child(self.render_tools("fs", cx))
                    .child(tool_button(
                        SharedString::from(format!("fs-min-{conn_id}")),
                        glyph::MINIMIZE,
                        "Minimizar janela",
                        ToolTone::Normal,
                        &p,
                        move |_, window, cx| {
                            keyboard_hook::clear_capture_for_session(&id_min);
                            window.minimize_window();
                            cx.stop_propagation();
                        },
                    ))
                    .child(tool_button(
                        SharedString::from(format!("fs-exit-{conn_id}")),
                        glyph::EXIT_FULLSCREEN,
                        "Sair da tela cheia",
                        ToolTone::Normal,
                        &p,
                        move |_, _, _| {
                            let _ = tx_fs.try_send(AppEvent::ToggleSessionFullscreen(id_fs.clone()));
                        },
                    ))
                    .when(is_detached, |el| {
                        el.child(tool_button(
                            SharedString::from(format!("fs-redock-{conn_id}")),
                            glyph::DOCK,
                            "Voltar para aba",
                            ToolTone::Normal,
                            &p,
                            move |_, _, _| {
                                let _ = tx_dock.try_send(AppEvent::RedockSession(id_dock.clone()));
                            },
                        ))
                    })
                    .child({
                        let id = id_close;
                        tool_button(
                            SharedString::from(format!("fs-close-{id}")),
                            glyph::CLOSE,
                            "Desconectar e fechar sessão",
                            ToolTone::Normal,
                            &p,
                            move |_, _, _| {
                                let _ = tx_close.try_send(AppEvent::CloseSession(id.clone()));
                            },
                        )
                    }),
            )
            .into_any_element()
    }

    pub fn render_session_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        for stale in self.stale_frames.drain(..) {
            cx.drop_image(stale, Some(window));
        }

        let new_hwnd = window_control::hwnd_from_window(window);
        if self.current_hwnd != new_hwnd {
            remote_cursor::clear_for_session(&self.conn.id);
            self.current_hwnd = new_hwnd;
            self.sync_remote_cursor_to_hwnd(true);
        }

        if self.focus_handle.is_focused(window)
            && window.is_window_active()
            && self.region_selection.is_none()
            && self.open_menu.is_none()
            && !matches!(self.status, SessionStatus::Disconnected(_))
            && let Some(handle) = &self.handle
            && let Some(hwnd) = new_hwnd
        {
            keyboard_hook::set_active_capture(
                self.conn.id.clone(),
                hwnd,
                handle.clone(),
                self.app_tx.clone(),
            );
        } else {
            keyboard_hook::clear_capture_for_session(&self.conn.id);
        }

        let bounds_cell = self.canvas_bounds.clone();
        let painted_cell = self.painted_image_bounds.clone();
        let entity_handle = cx.entity().downgrade();
        let scaling_mode = self.scaling_mode;
        let uses_fit = self.uses_fit_rendering();
        let has_frame = self.current_frame.is_some();
        if has_frame {
            self.frame_painted = true;
        } else {
            self.painted_image_bounds.set(Bounds::default());
        }

        let conn_id = self.conn.id.clone();
        let p = theme::palette(cx);
        let conn_name = self.conn.name.clone();
        let conn_host = format!("{}:{}", self.conn.host, self.conn.port);
        let status = self.status.clone();
        let current_frame = self.current_frame.clone();
        let is_fullscreen = self.is_fullscreen;
        let (fw_u32, fh_u32) = self.frame_size;
        let fw = fw_u32 as f32;
        let fh = fh_u32 as f32;
        let cur_bounds = self.canvas_bounds.get();
        let bw = f32::from(cur_bounds.size.width).max(0.0);
        let bh = f32::from(cur_bounds.size.height).max(0.0);
        let has_overflow = !uses_fit && has_frame && (fw > bw + 1.0 || fh > bh + 1.0);

        let canvas_tracker = canvas(
            move |bounds, window, cx| {
                let prev = bounds_cell.replace(bounds);
                let dw = (f32::from(bounds.size.width) - f32::from(prev.size.width)).abs();
                let dh = (f32::from(bounds.size.height) - f32::from(prev.size.height)).abs();
                if dw > 0.5 || dh > 0.5 {
                    if !uses_fit {
                        let entity = entity_handle.clone();
                        window.defer(cx, move |_, cx| {
                            let _ = entity.update(cx, |_, cx| cx.notify());
                        });
                    } else if scaling_mode == ScalingMode::AutoResize {
                        let raw_w = f32::from(bounds.size.width).round().max(0.0) as u16;
                        let raw_h = f32::from(bounds.size.height).round().max(0.0) as u16;
                        let entity = entity_handle.clone();
                        window.defer(cx, move |_, cx| {
                            let _ = entity.update(cx, |session, cx| {
                                session.schedule_remote_resize(raw_w, raw_h, cx);
                            });
                        });
                    }
                }
            },
            |_, _, _, _| {},
        )
        .size_full();

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(0x000000))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(canvas_tracker),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("rdp-viewport-{conn_id}")))
                            .absolute()
                            .inset_0()
                            .when(!uses_fit, |s| {
                                s.overflow_scroll().track_scroll(&self.scroll_handle)
                            })
                            .when(uses_fit, |s| s.overflow_hidden())
                            .when(self.region_selection.is_some(), |s| s.cursor_crosshair())
                            .track_focus(&self.focus_handle)
                            .on_hover(cx.listener(|this, hovered: &bool, window, _| {
                                this.current_hwnd = window_control::hwnd_from_window(window);
                                this.viewport_hovered = *hovered;
                                if !*hovered {
                                    this.pill_hovered = false;
                                }
                                this.sync_remote_cursor_to_hwnd(false);
                            }))
                            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                                this.handle_mouse_move(event, cx);
                            }))
                            .on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                this.handle_mouse_down(event, window, cx);
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                    this.handle_mouse_up(event, cx);
                                }),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                    this.handle_mouse_up(event, cx);
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Right,
                                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                    this.handle_mouse_up(event, cx);
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Middle,
                                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                    this.handle_mouse_up(event, cx);
                                }),
                            )
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                this.handle_scroll_wheel(event);
                                if this.status == SessionStatus::Connected {
                                    cx.stop_propagation();
                                }
                            }))
                            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, _| {
                                this.handle_modifiers_changed(event);
                            }))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                                this.handle_key_down(event, cx);
                            }))
                            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                                this.handle_key_up(event, cx);
                            }))
                            .when_some(current_frame, |el, frame| {
                                if uses_fit {
                                    let image_tracker = canvas(
                                        move |bounds, _, _| {
                                            let painted = ObjectFit::Contain.get_bounds(
                                                bounds,
                                                gpui_kit::size(
                                                    gpui_kit::DevicePixels(fw_u32 as i32),
                                                    gpui_kit::DevicePixels(fh_u32 as i32),
                                                ),
                                            );
                                            painted_cell.set(painted);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .size_full();
                                    el.child(
                                        div()
                                            .relative()
                                            .size_full()
                                            .child(
                                                img(frame)
                                                    .debug_selector(|| "rdp-img".to_string())
                                                    .absolute()
                                                    .inset_0()
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .inset_0()
                                                    .child(image_tracker),
                                            ),
                                    )
                                } else {
                                    let image_tracker = canvas(
                                        move |bounds, _, _| {
                                            painted_cell.set(bounds);
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .size_full();
                                    let content_w = fw.max(bw);
                                    let content_h = fh.max(bh);
                                    el.child(
                                        div()
                                            .w(px(content_w))
                                            .h(px(content_h))
                                            .flex()
                                            .when(bw > fw, |d| d.justify_center())
                                            .when(bh > fh, |d| d.items_center())
                                            .child(
                                                div()
                                                    .relative()
                                                    .w(px(fw))
                                                    .h(px(fh))
                                                    .flex_shrink_0()
                                                    .child(
                                                        img(frame)
                                                            .debug_selector(|| "rdp-img".to_string())
                                                            .size_full(),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .inset_0()
                                                            .child(image_tracker),
                                                    ),
                                            ),
                                    )
                                }
                            }),
                    )
                    .when(has_overflow && !is_fullscreen, |el| {
                        el.child(Scrollbar::new(&self.scroll_handle).mode(ScrollbarMode::Always))
                    })
                    .when(matches!(status, SessionStatus::Connecting) && !has_frame, |el| {
                        el.child(render_overlay_card(
                            glyph::MONITOR,
                            p.accent,
                            format!("Conectando a {conn_name}"),
                            conn_host,
                            OVERLAY_WIDTH,
                            Vec::new(),
                            &p,
                        ))
                    })
                    .when_some(
                        match &status {
                            SessionStatus::Disconnected(reason) => Some(reason.clone()),
                            _ => None,
                        },
                        |el, reason| {
                            let is_error = !reason.contains("usuário")
                                && !reason.contains("encerrada");
                            let close_id = conn_id.clone();
                            let tx_close = self.app_tx.clone();
                            let actions = div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    button(
                                        SharedString::from(format!("overlay-reconnect-{conn_id}")),
                                        ButtonKind::Accent,
                                        Some(glyph::REFRESH),
                                        "Reconectar",
                                        CONTROL_HEIGHT,
                                        &p,
                                    )
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        // O teclado volta para a sessão quando este cartão some.
                                        window.focus(&this.focus_handle, cx);
                                        this.reconnect(cx);
                                    })),
                                )
                                .child(
                                    button(
                                        SharedString::from(format!("overlay-close-{close_id}")),
                                        ButtonKind::Subtle,
                                        None,
                                        "Fechar",
                                        CONTROL_HEIGHT,
                                        &p,
                                    )
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, _, _| {
                                        let _ = tx_close
                                            .try_send(AppEvent::CloseSession(close_id.clone()));
                                    }),
                                )
                                .into_any_element();
                            el.child(render_overlay_card(
                                glyph::WARNING,
                                if is_error { p.danger } else { p.warning },
                                "Sessão encerrada".to_string(),
                                format!("{conn_name}: {reason}"),
                                OVERLAY_WIDTH,
                                vec![actions],
                                &p,
                            ))
                        },
                    )
                    .when_some(
                        match &status {
                            SessionStatus::UntrustedCertificate(certificate) => Some(certificate),
                            _ => None,
                        },
                        |el, certificate| {
                            el.child(self.render_certificate_warning(certificate, &p, cx))
                        },
                    )
                    .when_some(
                        self.recorder.as_ref().and_then(|r| r.region()),
                        |el, region| {
                            if let Some(frame) = self.render_recording_region_frame(region) {
                                el.child(frame)
                            } else {
                                el
                            }
                        },
                    )
                    .when_some(self.region_selection, |el, sel| {
                        el.child(self.render_region_selection_overlay(sel, cx))
                    })
                    .when(is_fullscreen, |el| el.child(self.render_fullscreen_pill(cx)))
                    .when_some(self.capture_notice.clone(), |el, (msg, is_err)| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(14.))
                                .right(px(14.))
                                .max_w(px(460.))
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(p.flyout)
                                .border_1()
                                .border_color(p.stroke)
                                .shadow_lg()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.))
                                .text_sm()
                                .text_color(p.text)
                                .child(
                                    div()
                                        .text_color(if is_err { p.danger } else { p.success })
                                        .child(icon(
                                            if is_err { glyph::WARNING } else { glyph::CHECK },
                                            16.,
                                        )),
                                )
                                .child(div().min_w_0().child(msg)),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_certificate_warning(
        &self,
        certificate: &UntrustedCertificate,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let changed = certificate.previous.is_some();
        let (card_glyph, color, heading, message) = if changed {
            (
                glyph::WARNING,
                p.danger,
                "O certificado do servidor mudou",
                "Pode ser uma renovação ou alguém interceptando a conexão. Confirme com o \
                 administrador antes de continuar. Nenhuma senha foi enviada ao servidor.",
            )
        } else {
            (
                glyph::SHIELD,
                p.warning,
                "Você confia neste servidor?",
                "Não foi possível confirmar a identidade dele. Nenhuma senha foi enviada a ele.",
            )
        };

        let text = |value: &str| div().child(value.to_string()).into_any_element();
        let mut rows = vec![
            (
                if certificate.is_gateway { "RD Gateway" } else { "Servidor RDP" }.to_string(),
                text(&certificate.endpoint),
            ),
            ("Motivo".to_string(), text(certificate.reason)),
        ];
        if let Some(subject) = &certificate.subject {
            rows.push(("Emitido para".to_string(), text(subject)));
        }
        if let Some(valid_until) = &certificate.valid_until {
            rows.push(("Válido até".to_string(), text(valid_until)));
        }
        if let Some(previous) = &certificate.previous {
            let label = trusted_since(previous).map_or_else(
                || "Confiável antes".to_string(),
                |date| format!("Confiável desde {date}"),
            );
            rows.push((label, render_fingerprint(&previous.fingerprint, p.muted)));
            rows.push((
                "Recebido agora".to_string(),
                render_fingerprint(&certificate.fingerprint, p.danger),
            ));
        } else {
            rows.push((
                "Impressão digital SHA-256".to_string(),
                render_fingerprint(&certificate.fingerprint, p.text),
            ));
        }
        let details = card(p)
            .px(px(16.))
            .py(px(4.))
            .text_sm()
            .children(rows.into_iter().enumerate().map(|(idx, (label, value))| {
                div()
                    .py(px(8.))
                    .flex()
                    .flex_row()
                    .gap(px(12.))
                    .when(idx > 0, |el| el.border_t_1().border_color(p.stroke))
                    .child(
                        div()
                            .w(px(108.))
                            .flex_shrink_0()
                            .text_color(p.muted)
                            .child(label),
                    )
                    .child(div().flex_1().min_w_0().child(value))
            }))
            .into_any_element();

        let action = |name: &str, kind, label: &'static str| {
            button(
                SharedString::from(format!("certificate-{name}-{}", self.conn.id)),
                kind,
                None,
                label,
                CONTROL_HEIGHT,
                p,
            )
            .debug_selector({
                let selector = format!("certificate-{name}");
                move || selector
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let accept = |remember| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                // O teclado volta para a sessão quando este cartão some.
                window.focus(&this.focus_handle, cx);
                this.accept_certificate(remember, cx);
            })
        };
        let (trust_kind, trust_label) = if changed {
            (ButtonKind::Danger, "Confiar no novo certificado")
        } else {
            (ButtonKind::Accent, "Confiar e conectar")
        };
        let (close_id, tx_close) = (self.conn.id.clone(), self.app_tx.clone());
        let actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(action("trust", trust_kind, trust_label).on_click(accept(true)))
            .child(action("once", ButtonKind::Standard, "Só desta vez").on_click(accept(false)))
            .child(div().flex_1())
            .child(
                action("cancel", ButtonKind::Subtle, "Cancelar").on_click(move |_, _, _| {
                    let _ = tx_close.try_send(AppEvent::CloseSession(close_id.clone()));
                }),
            )
            .into_any_element();

        render_overlay_card(
            card_glyph,
            color,
            heading.to_string(),
            message.to_string(),
            CERTIFICATE_CARD_WIDTH,
            vec![details, actions],
            p,
        )
    }

    /// Moldura vermelha sutil (4 faixas de 2px que não bloqueiam cliques) indicando
    /// exatamente qual área está sendo gravada.
    fn render_recording_region_frame(&self, region: CaptureRegion) -> Option<AnyElement> {
        let (left, top, width, height) = self.remote_region_to_viewport_rect(region)?;
        let border = theme::color_alpha(theme::DANGER_FILL, 0.9);
        let t = 2.0_f32;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(t)).bg(border))
                .child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px((top + height - t).max(top)))
                        .w(px(width))
                        .h(px(t))
                        .bg(border),
                )
                .child(div().absolute().left(px(left)).top(px(top)).w(px(t)).h(px(height)).bg(border))
                .child(
                    div()
                        .absolute()
                        .left(px((left + width - t).max(left)))
                        .top(px(top))
                        .w(px(t))
                        .h(px(height))
                        .bg(border),
                )
                .into_any_element(),
        )
    }

    /// Overlay estilo Snipping Tool sobre o viewport para seleção de área.
    fn render_region_selection_overlay(
        &self,
        sel: RegionSelectionState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = self.canvas_bounds.get();
        let vw = f32::from(bounds.size.width).max(1.0);
        let vh = f32::from(bounds.size.height).max(1.0);
        let p = theme::palette(cx);
        let mask_bg = theme::color_alpha(0x000000, 0.48);

        let rect_opt = sel.anchor_local.zip(sel.current_local).map(|(a, b)| {
            let x0 = a.0.min(b.0).clamp(0.0, vw);
            let y0 = a.1.min(b.1).clamp(0.0, vh);
            let x1 = a.0.max(b.0).clamp(0.0, vw);
            let y1 = a.1.max(b.1).clamp(0.0, vh);
            (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
        });

        let remote_dims = sel
            .anchor_local
            .zip(sel.current_local)
            .and_then(|(a, b)| self.viewport_local_to_remote_region(a, b));

        let action = sel.action;
        let mode_label = match action {
            CaptureActionKind::Screenshot => "Capturar área: arraste para selecionar • Esc para cancelar",
            CaptureActionKind::Record => "Gravar área: arraste para selecionar • Esc para cancelar",
        };
        let conn_id = self.conn.id.clone();

        div()
            .absolute()
            .inset_0()
            .when_none(&rect_opt, |el| el.bg(mask_bg))
            .when_some(rect_opt, |el, (x, y, w, h)| {
                let right_x = (x + w).min(vw);
                let bottom_y = (y + h).min(vh);
                let badge_y = if y >= 26.0 { y - 24.0 } else { (bottom_y + 4.0).min(vh - 22.0) };
                el
                    // 4 faixas escuras ao redor do retângulo selecionado
                    .child(div().absolute().left(px(0.)).top(px(0.)).w(px(vw)).h(px(y)).bg(mask_bg))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(bottom_y))
                            .w(px(vw))
                            .h(px((vh - bottom_y).max(0.0)))
                            .bg(mask_bg),
                    )
                    .child(div().absolute().left(px(0.)).top(px(y)).w(px(x)).h(px(h)).bg(mask_bg))
                    .child(
                        div()
                            .absolute()
                            .left(px(right_x))
                            .top(px(y))
                            .w(px((vw - right_x).max(0.0)))
                            .h(px(h))
                            .bg(mask_bg),
                    )
                    // Borda azul destacando o retângulo selecionado
                    .child(
                        div()
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(w.max(1.0)))
                            .h(px(h.max(1.0)))
                            .border_2()
                            .border_color(p.accent),
                    )
                    // Badge com dimensões reais no servidor remoto
                    .when_some(remote_dims, |el, r| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(x.min((vw - 96.0).max(0.0))))
                                .top(px(badge_y))
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(CONTROL_RADIUS))
                                .bg(p.flyout)
                                .border_1()
                                .border_color(p.stroke)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(format!("{} × {}", r.width, r.height)),
                        )
                    })
            })
            // Barra de instruções no topo do viewport
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .pl(px(14.))
                            .pr(px(6.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(p.flyout)
                            .text_color(p.text)
                            .border_1()
                            .border_color(p.stroke)
                            .shadow_lg()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(icon(
                                match action {
                                    CaptureActionKind::Screenshot => glyph::CAMERA,
                                    CaptureActionKind::Record => glyph::VIDEO,
                                },
                                16.,
                            ))
                            .child(div().text_sm().child(mode_label))
                            .child(
                                button(
                                    SharedString::from(format!("sel-full-{conn_id}")),
                                    ButtonKind::Standard,
                                    None,
                                    "Tela inteira",
                                    COMPACT_HEIGHT,
                                    &p,
                                )
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| this.capture(action, cx))),
                            )
                            .child(
                                button(
                                    SharedString::from(format!("sel-cancel-{conn_id}")),
                                    ButtonKind::Subtle,
                                    None,
                                    "Cancelar",
                                    COMPACT_HEIGHT,
                                    &p,
                                )
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_region_selection(cx);
                                })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn is_nearly_black_frame(bgra: &[u8]) -> bool {
    let pixel_count = bgra.len() / 4;
    if pixel_count == 0 {
        return true;
    }
    let step = (pixel_count / 512).max(1);
    let mut sampled = 0usize;
    let mut non_black = 0usize;
    let mut idx = 0usize;
    while idx < pixel_count {
        let off = idx * 4;
        if bgra[off] > 4 || bgra[off + 1] > 4 || bgra[off + 2] > 4 {
            non_black += 1;
        }
        sampled += 1;
        idx += step;
    }
    sampled > 0 && non_black * 50 < sampled
}

fn is_modifier_key_name(key_lower: &str) -> bool {
    matches!(
        key_lower,
        "control" | "shift" | "alt" | "platform" | "super" | "meta" | "win" | "altgraph"
    )
}

pub(crate) fn status_badge_info(
    status: &SessionStatus,
    frame_size: (u32, u32),
    p: &Palette,
) -> (Hsla, String) {
    match status {
        SessionStatus::Connecting => (p.warning, "Conectando...".to_string()),
        SessionStatus::Connected if frame_size.0 > 0 && frame_size.1 > 0 => (
            p.success,
            format!("Conectado • {}×{}", frame_size.0, frame_size.1),
        ),
        SessionStatus::Connected => (p.success, "Conectado".to_string()),
        SessionStatus::UntrustedCertificate(_) => {
            (p.warning, "Certificado não confiável".to_string())
        }
        SessionStatus::Disconnected(_) => (p.danger, "Desconectado".to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTone {
    Normal,
    Active,
    Danger,
}

impl ToolTone {
    fn active(active: bool) -> Self {
        if active { Self::Active } else { Self::Normal }
    }
}

/// Botão das barras da sessão. Não recebe foco, para o teclado continuar no computador remoto.
pub fn tool_button(
    id: SharedString,
    glyph: &'static str,
    tooltip: impl Into<SharedString>,
    tone: ToolTone,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = *p;
    let tip: SharedString = tooltip.into();
    let active = tone == ToolTone::Active;
    div()
        .id(id)
        .size(px(COMPACT_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(if active {
            p.stroke
        } else {
            p.stroke.opacity(0.)
        })
        .when(active, |el| el.bg(p.control_hover))
        .text_color(if tone == ToolTone::Danger {
            p.danger
        } else {
            p.text
        })
        .cursor_pointer()
        .hover(move |s| s.bg(p.control_hover))
        .active(move |s| s.bg(p.control_pressed))
        .role(Role::Button)
        .aria_label(tip.clone())
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(icon(glyph, 14.))
        .into_any_element()
}

fn tool_separator(p: &Palette) -> AnyElement {
    div()
        .w(px(1.))
        .h(px(16.))
        .mx(px(4.))
        .flex_shrink_0()
        .bg(p.stroke)
        .into_any_element()
}

/// Botão com um painel flutuante logo abaixo, quando houver `content`.
fn tool_with_menu(
    trigger: AnyElement,
    menu_id: SharedString,
    width: f32,
    content: Option<AnyElement>,
    p: &Palette,
) -> AnyElement {
    let p = *p;
    div()
        .relative()
        .child(trigger)
        .when_some(content, move |el, content| {
            el.child(
                div()
                    .absolute()
                    .right_0()
                    .top(px(COMPACT_HEIGHT + 8.))
                    .child(
                        deferred(
                            anchored()
                                .anchor(Anchor::TopRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(
                                    div()
                                        .id(menu_id)
                                        .w(px(width))
                                        .bg(p.flyout)
                                        .text_color(p.text)
                                        .border_1()
                                        .border_color(p.stroke)
                                        .rounded(px(8.))
                                        .shadow_lg()
                                        .occlude()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .child(content),
                                ),
                        )
                        .with_priority(10),
                    ),
            )
        })
        .into_any_element()
}

fn menu_items(items: Vec<AnyElement>) -> AnyElement {
    div()
        .p(px(4.))
        .flex()
        .flex_col()
        .children(items)
        .into_any_element()
}

fn tool_menu_item(
    id: SharedString,
    item_glyph: &'static str,
    label: &'static str,
    tooltip: Option<&'static str>,
    selected: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = *p;
    div()
        .id(id)
        .w_full()
        .h(px(34.))
        .px(px(11.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .rounded(px(CONTROL_RADIUS))
        .text_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(p.control_hover))
        .active(move |s| s.bg(p.control_pressed))
        .when_some(tooltip, |el, tooltip| {
            el.tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(icon(item_glyph, 14.))
        .child(div().flex_1().min_w_0().child(label))
        .when(selected, |el| {
            el.child(
                div()
                    .text_color(p.accent)
                    .child(icon(glyph::CHECK, 12.)),
            )
        })
        .into_any_element()
}

/// Em duas linhas de 16 bytes, para dar para comparar.
fn render_fingerprint(fingerprint: &str, color: Hsla) -> AnyElement {
    const BYTES_PER_LINE: usize = 16;
    let bytes: Vec<&str> = fingerprint.split(':').collect();
    div()
        .font_family("Consolas")
        .text_xs()
        .text_color(color)
        .children(
            bytes
                .chunks(BYTES_PER_LINE)
                .map(|line| div().child(line.join(":"))),
        )
        .into_any_element()
}

/// Cartão sobre a área da sessão, enquanto conecta ou depois que ela termina.
fn render_overlay_card(
    card_glyph: &'static str,
    color: Hsla,
    heading: String,
    message: String,
    width: f32,
    content: Vec<AnyElement>,
    p: &Palette,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .bg(theme::color_alpha(0x000000, 0.55))
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .child(
            div()
                .id("session-overlay-card")
                .w(px(width))
                .max_w_full()
                .max_h_full()
                .overflow_y_scroll()
                .p(px(24.))
                .rounded(px(8.))
                .bg(p.dialog())
                .text_color(p.text)
                .border_1()
                .border_color(p.stroke)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(16.))
                        .child(div().text_color(color).child(icon(card_glyph, 28.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(title(heading))
                                .child(div().text_sm().text_color(p.muted).child(message)),
                        ),
                )
                .children(content),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Render, TestAppContext, point};

    struct TestHost {
        session: gpui_kit::Entity<RdpSession>,
        top_bar_height: f32,
    }

    impl Render for TestHost {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let view = self.session.update(cx, |s, cx| s.render_session_view(window, cx));
            div()
                .size_full()
                .flex()
                .flex_col()
                .when(self.top_bar_height > 0.0, |el| {
                    el.child(div().h(px(self.top_bar_height)).w_full().flex_shrink_0())
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .overflow_hidden()
                        .child(view),
                )
        }
    }

    fn make_session(
        cx: &mut gpui_kit::App,
        scaling_mode: ScalingMode,
        is_detached: bool,
        fw: u32,
        fh: u32,
    ) -> gpui_kit::Entity<RdpSession> {
        let mut conn: RdpConnection = serde_json::from_str("{}").unwrap();
        conn.id = "test-id".into();
        conn.name = "test".into();
        conn.host = "127.0.0.1".into();
        conn.display.scaling_mode = Some(scaling_mode);
        conn.display.smart_sizing = scaling_mode != ScalingMode::RealScale;
        let (tx, _rx) = async_channel::bounded(8);
        let dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(StorageService::with_dir(dir.keep()));
        cx.new(|cx| {
            let mut s = RdpSession::new(conn, tx, storage, cx);
            s.is_detached = is_detached;
            let rgba = RgbaImage::new(fw, fh);
            s.current_frame = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                ImageFrame::new(rgba)
            ])));
            s.frame_size = (fw, fh);
            s.status = SessionStatus::Connected;
            s
        })
    }

    fn untrusted_certificate() -> Box<UntrustedCertificate> {
        Box::new(UntrustedCertificate {
            endpoint: "127.0.0.1:1".into(),
            is_gateway: false,
            fingerprint: "AA:BB".into(),
            reason: "Motivo",
            subject: None,
            valid_until: None,
            previous: None,
        })
    }

    #[gpui_kit::test]
    fn certificate_warning_survives_the_disconnect_that_follows_it(cx: &mut TestAppContext) {
        let session = cx.update(|cx| make_session(cx, ScalingMode::FitWindow, false, 800, 600));
        session.update(cx, |s, cx| {
            let generation = s.connection_gen;
            s.handle_session_event(SessionEvent::UntrustedCertificate(untrusted_certificate()), cx);
            assert!(matches!(s.status, SessionStatus::UntrustedCertificate(_)));
            assert!(s.handle.is_none());
            // É o que faz o laço de eventos descartar o que a conexão recusada ainda enviar.
            assert_ne!(s.connection_gen, generation);
        });
    }

    #[gpui_kit::test]
    fn certificate_is_remembered_only_when_asked(cx: &mut TestAppContext) {
        for (button, remembered) in [("certificate-once", false), ("certificate-trust", true)] {
            let session = cx.update(|cx| make_session(cx, ScalingMode::FitWindow, false, 800, 600));
            session.update(cx, |s, _| {
                // Sem host a reconexão falha antes de abrir a rede.
                s.conn.host.clear();
                s.status = SessionStatus::UntrustedCertificate(untrusted_certificate());
            });
            let (_, cx) = cx.add_window_view(|_, _| TestHost {
                session: session.clone(),
                top_bar_height: 0.0,
            });
            draw_frame(cx);
            let bounds = cx.debug_bounds(button).expect("botão visível");
            cx.simulate_click(bounds.center(), Modifiers::default());
            session.update(cx, |s, _| {
                assert!(!matches!(s.status, SessionStatus::UntrustedCertificate(_)));
                let saved = s.storage.trusted_certificate("127.0.0.1:1");
                assert_eq!(saved.is_some(), remembered);
            });
        }
    }

    fn draw_frame(cx: &mut gpui_kit::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
    }

    #[gpui_kit::test]
    fn audio_controls_change_volume_mute_and_microphone(cx: &mut TestAppContext) {
        let session = cx.update(|cx| make_session(cx, ScalingMode::FitWindow, false, 800, 600));
        session.update(cx, |s, cx| {
            assert!(!s.audio.is_microphone_enabled());
            s.toggle_microphone(cx);
            assert!(s.audio.is_microphone_enabled());

            s.toggle_sound(cx);
            assert!(s.audio.is_muted());
            s.set_volume(30, cx);
            assert_eq!((s.audio.volume(), s.audio.is_muted()), (30, false));

            // Sem som redirecionado não há o que silenciar.
            s.sound_redirected = false;
            s.toggle_sound(cx);
            assert!(!s.audio.is_muted());
        });
    }

    #[gpui_kit::test]
    fn scaled_mode_constrains_img_to_viewport_and_maps_clicks_accurately(cx: &mut TestAppContext) {
        let session = cx.update(|cx| make_session(cx, ScalingMode::FitWindow, false, 1920, 1080));
        let (_view, cx) = cx.add_window_view(|_, _| TestHost {
            session: session.clone(),
            top_bar_height: 40.0, // app titlebar with embedded tabs
        });

        draw_frame(cx);

        let img_bounds = cx.debug_bounds("rdp-img").expect("rdp-img bounds");
        cx.update(|_, cx| {
            let s = session.read(cx);
            let cb = s.canvas_bounds.get();
            let painted = s.painted_image_bounds.get();

            // img element must NOT expand to 1080px tall inside the 1040px viewport
            assert_eq!(img_bounds, cb);
            assert!(f32::from(painted.size.height) <= f32::from(cb.size.height) + 0.5);

            // Top-left, center, and bottom-right of the painted image map to exact remote coords
            let tl = s.map_to_remote(painted.origin).unwrap();
            let center = s.map_to_remote(painted.center()).unwrap();
            let br = s
                .map_to_remote(point(
                    painted.origin.x + painted.size.width,
                    painted.origin.y + painted.size.height,
                ))
                .unwrap();
            assert_eq!(tl, (0, 0));
            assert!((center.0 as i32 - 960).abs() <= 1);
            assert!((center.1 as i32 - 540).abs() <= 1);
            assert_eq!(br, (1919, 1079));
        });
    }

    #[gpui_kit::test]
    fn one_to_one_mode_tracks_scroll_and_detached_window_offset(cx: &mut TestAppContext) {
        let session = cx.update(|cx| make_session(cx, ScalingMode::RealScale, true, 1920, 1080));
        let (_view, cx) = cx.add_window_view(|_, _| TestHost {
            session: session.clone(),
            top_bar_height: 34.0, // detached window titlebar
        });

        // First draw captures canvas_bounds and schedules deferred sync for 1:1 wrapper; second draw settles it
        draw_frame(cx);
        draw_frame(cx);

        cx.update(|_, cx| {
            let s = session.read(cx);
            let cb = s.canvas_bounds.get();
            let painted = s.painted_image_bounds.get();
            assert_eq!(f32::from(cb.origin.y), 34.0);
            assert_eq!(f32::from(painted.origin.y), 34.0);
            assert_eq!(s.map_to_remote(point(px(100.0), px(34.0))), Some((100, 0)));
            assert_eq!(s.map_to_remote(point(px(100.0), px(234.0))), Some((100, 200)));

            // Scroll down 20px inside 1:1 viewport
            s.scroll_handle.set_offset(point(px(0.0), px(-20.0)));
        });

        draw_frame(cx);

        cx.update(|_, cx| {
            let s = session.read(cx);
            let painted = s.painted_image_bounds.get();
            assert_eq!(f32::from(painted.origin.y), 14.0);
            assert_eq!(s.map_to_remote(point(px(100.0), px(34.0))), Some((100, 20)));
        });

        // Switch to FitWindow and verify immediate alignment
        cx.update(|_, cx| {
            session.update(cx, |s, cx| s.set_scaling_mode(ScalingMode::FitWindow, cx));
        });
        draw_frame(cx);

        let img_bounds = cx.debug_bounds("rdp-img").expect("rdp-img bounds");
        cx.update(|_, cx| {
            let s = session.read(cx);
            let cb = s.canvas_bounds.get();
            let painted = s.painted_image_bounds.get();
            assert_eq!(img_bounds, cb);
            assert_eq!(s.map_to_remote(painted.origin), Some((0, 0)));
        });
    }

    #[gpui_kit::test]
    fn auto_resize_mode_keeps_clicks_aligned_before_and_after_remote_resize(
        cx: &mut TestAppContext,
    ) {
        let session = cx.update(|cx| make_session(cx, ScalingMode::AutoResize, false, 1920, 1080));
        let (_view, cx) = cx.add_window_view(|_, _| TestHost {
            session: session.clone(),
            top_bar_height: 40.0, // viewport will be 1920x1040 starting at y=40
        });

        // Before server responds with resized frame: fallback Contain keeps clicks aligned
        draw_frame(cx);
        let img_before = cx.debug_bounds("rdp-img").expect("rdp-img before resize");
        cx.update(|_, cx| {
            let s = session.read(cx);
            let cb = s.canvas_bounds.get();
            let painted = s.painted_image_bounds.get();
            assert_eq!(img_before, cb);
            assert_eq!(s.map_to_remote(painted.origin), Some((0, 0)));
            let center = s.map_to_remote(painted.center()).unwrap();
            assert!((center.0 as i32 - 960).abs() <= 1);
            assert!((center.1 as i32 - 540).abs() <= 1);
        });

        // Simulate server sending the dynamically resized 1920x1040 desktop frame
        cx.update(|_, cx| {
            session.update(cx, |s, cx| {
                let rgba = RgbaImage::new(1920, 1040);
                s.current_frame = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                    ImageFrame::new(rgba)
                ])));
                s.frame_size = (1920, 1040);
                cx.notify();
            });
        });
        draw_frame(cx);

        let img_after = cx.debug_bounds("rdp-img").expect("rdp-img after resize");
        cx.update(|_, cx| {
            let s = session.read(cx);
            let cb = s.canvas_bounds.get();
            let painted = s.painted_image_bounds.get();
            assert_eq!(img_after, cb);
            assert_eq!(painted, cb);
            assert_eq!(s.map_to_remote(point(px(0.0), px(40.0))), Some((0, 0)));
            assert_eq!(s.map_to_remote(point(px(500.0), px(340.0))), Some((500, 300)));
            assert_eq!(s.map_to_remote(point(px(1920.0), px(1080.0))), Some((1919, 1039)));
        });
    }

    #[test]
    fn scaling_mode_legacy_fallback_and_roundtrip() {
        use crate::models::RdpDisplayConfig;
        let legacy_true: RdpDisplayConfig =
            serde_json::from_str(r#"{"smartSizing":true}"#).unwrap();
        assert_eq!(legacy_true.effective_scaling_mode(), ScalingMode::FitWindow);

        let legacy_false: RdpDisplayConfig =
            serde_json::from_str(r#"{"smartSizing":false}"#).unwrap();
        assert_eq!(legacy_false.effective_scaling_mode(), ScalingMode::RealScale);

        let explicit_auto: RdpDisplayConfig =
            serde_json::from_str(r#"{"smartSizing":true,"scalingMode":"auto_resize"}"#).unwrap();
        assert_eq!(explicit_auto.effective_scaling_mode(), ScalingMode::AutoResize);

        // Black-frame detection during RDP resize reactivation
        let black = vec![0u8; 640 * 480 * 4];
        assert!(is_nearly_black_frame(&black));
        let mut desktop = vec![0u8; 640 * 480 * 4];
        for px in desktop.chunks_exact_mut(4) {
            px[0] = 30;
            px[1] = 60;
            px[2] = 120;
            px[3] = 255;
        }
        assert!(!is_nearly_black_frame(&desktop));
    }
}

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, WeakEntity, Window, canvas, div,
    img, px, rgb,
};
use image::{Frame as ImageFrame, RgbaImage};
use zeroize::Zeroizing;

use crate::models::connection::RdpConnection;
use crate::platform::{AppEvent, keyboard_hook, remote_cursor, window_control};
use crate::services::capture::{self, SessionRecorder};
use crate::services::ironrdp_session::{
    IronRdpHandle, RemotePointerUpdate, SessionEvent, SessionStatus, clamp_even_dimension,
    keystroke_to_rdp_input, resolve_initial_desktop_size, spawn_session,
};
use crate::services::storage::StorageService;
use crate::ui::theme;

const MAX_STALE_FRAMES: usize = 8;
const ESTIMATED_PILL_WIDTH: f32 = 580.0;
const PILL_EDGE_MARGIN: f32 = 8.0;

/// GPUI entity that owns a live embedded IronRDP session, its decoded video frame,
/// input translation (mouse, keyboard, wheel, modifiers), and dynamic desktop resize.
pub struct RdpSession {
    pub conn: RdpConnection,
    pub password: Zeroizing<String>,
    pub status: SessionStatus,
    pub smart_sizing: bool,
    pub is_fullscreen: bool,
    pub is_detached: bool,

    pub current_frame: Option<Arc<RenderImage>>,
    pub frame_size: (u32, u32),
    last_frame_bgra: Option<Arc<Vec<u8>>>,
    frame_painted: bool,
    stale_frames: Vec<Arc<RenderImage>>,

    pub canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub handle: Option<IronRdpHandle>,
    pub focus_handle: FocusHandle,
    pub app_tx: async_channel::Sender<AppEvent>,
    storage: Arc<StorageService>,

    recorder: Option<SessionRecorder>,
    capture_notice: Option<(String, bool)>,
    capture_notice_gen: u64,

    last_modifiers: Modifiers,
    resize_gen: u64,
    last_requested_size: (u16, u16),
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
        let smart_sizing = conn.display.smart_sizing;
        Self {
            conn,
            password: Zeroizing::new(String::new()),
            status: SessionStatus::Connecting,
            smart_sizing,
            is_fullscreen: false,
            is_detached: false,
            current_frame: None,
            frame_size: (0, 0),
            last_frame_bgra: None,
            frame_painted: false,
            stale_frames: Vec::new(),
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            handle: None,
            focus_handle: cx.focus_handle(),
            app_tx,
            storage,
            recorder: None,
            capture_notice: None,
            capture_notice_gen: 0,
            last_modifiers: Modifiers::default(),
            resize_gen: 0,
            last_requested_size: (0, 0),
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
        self.last_requested_size = desktop_size;
        self.status = SessionStatus::Connecting;
        self.last_modifiers = Modifiers::default();
        self.last_pointer = RemotePointerUpdate::Default;
        remote_cursor::clear_for_session(&self.conn.id);

        match spawn_session(&self.conn, &self.password, desktop_size) {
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

    /// Captura a tela atual da sessão, salva PNG no diretório configurado e copia para o clipboard.
    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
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
                    capture::save_screenshot_and_copy(&frame_bgra, width, height, &conn_name, &dir)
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

    /// Inicia ou finaliza a gravação de vídeo (.avi) no diretório configurado.
    pub fn toggle_recording(&mut self, cx: &mut Context<Self>) {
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

        match SessionRecorder::start(frame_bgra, width, height, &conn_name, &dir) {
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

    pub fn toggle_smart_sizing(&mut self, cx: &mut Context<Self>) {
        self.smart_sizing = !self.smart_sizing;
        if !self.smart_sizing && self.status == SessionStatus::Connected {
            let (w, h) = self.current_viewport_or_default();
            self.on_viewport_resized(w, h, cx);
        }
        cx.notify();
    }

    pub fn update_connection_metadata(&mut self, conn: RdpConnection, cx: &mut Context<Self>) {
        self.conn = conn;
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
                    }
                    cx.notify();
                }
            }
            SessionEvent::Pointer(ptr_update) => {
                self.last_pointer = ptr_update;
                self.sync_remote_cursor_to_hwnd(true);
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

    fn on_viewport_resized(&mut self, raw_w: u16, raw_h: u16, cx: &mut Context<Self>) {
        if self.smart_sizing || !matches!(self.status, SessionStatus::Connected) {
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
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |session, _| {
                if session.resize_gen == resize_token
                    && !session.smart_sizing
                    && matches!(session.status, SessionStatus::Connected)
                    && let Some(handle) = &session.handle
                {
                    session.last_requested_size = pending;
                    handle.send_resize(pending.0, pending.1, 100);
                }
            });
        })
        .detach();
    }

    fn map_to_remote(&self, pos: Point<Pixels>) -> Option<(u16, u16)> {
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
        let local_x = f32::from(pos.x) - f32::from(bounds.origin.x);
        let local_y = f32::from(pos.y) - f32::from(bounds.origin.y);

        // Matches ObjectFit::Contain centering and proportional scaling.
        let scale = (bw / fw).min(bh / fh);
        if scale <= 0.0 {
            return None;
        }
        let render_w = fw * scale;
        let render_h = fh * scale;
        let off_x = (bw - render_w) * 0.5;
        let off_y = (bh - render_h) * 0.5;

        let rx = ((local_x - off_x) / scale).round().clamp(0.0, fw - 1.0) as u16;
        let ry = ((local_y - off_y) / scale).round().clamp(0.0, fh - 1.0) as u16;
        Some((rx, ry))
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
        let Some(handle) = &self.handle else { return };
        if let Some((x, y)) = self.map_to_remote(event.position) {
            handle.send_mouse_move(x, y);
        }
    }

    fn handle_mouse_down(
        &self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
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

    fn handle_mouse_up(&mut self, event: &MouseUpEvent) {
        if self.pill_drag_start.is_some() {
            if event.button == MouseButton::Left {
                self.pill_drag_start = None;
                self.sync_remote_cursor_to_hwnd(false);
            }
            return;
        }
        let Some(handle) = &self.handle else { return };
        if let Some((x, y)) = self.map_to_remote(event.position) {
            handle.send_mouse_button(x, y, event.button, false);
        }
    }

    fn handle_scroll_wheel(&self, event: &ScrollEvent) {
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
        if keyboard_hook::is_capturing_session(&self.conn.id) {
            cx.stop_propagation();
            return;
        }
        let key_lower = event.keystroke.key.to_ascii_lowercase();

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

    fn render_docked_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let conn_id = self.conn.id.clone();
        let (dot_color, status_label) = status_badge_info(&self.status, self.frame_size);
        let is_disconnected = matches!(self.status, SessionStatus::Disconnected(_));
        let smart_sizing = self.smart_sizing;
        let is_recording = self.is_recording();

        div()
            .h(px(36.))
            .w_full()
            .px(px(12.))
            .flex_shrink_0()
            .bg(rgb(theme::BG_SLATE_900))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SLATE_800))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(div().size(px(8.)).rounded_full().bg(rgb(dot_color)).flex_shrink_0())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::TEXT_SLATE_100))
                            .truncate()
                            .child(self.conn.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_SLATE_400))
                            .truncate()
                            .child(format!("{}:{} • {}", self.conn.host, self.conn.port, status_label)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .child(toolbar_icon_button(
                        SharedString::from(format!("screenshot-{conn_id}")),
                        IconName::Camera,
                        "Capturar tela (PNG + área de transferência)",
                        ToolbarButtonTone::Normal,
                        cx.listener(|this, _, _, cx| {
                            this.take_screenshot(cx);
                        }),
                    ))
                    .child(toolbar_icon_button(
                        SharedString::from(format!("record-{conn_id}")),
                        if is_recording {
                            IconName::CircleStop
                        } else {
                            IconName::Video
                        },
                        if is_recording {
                            "Parar gravação"
                        } else {
                            "Iniciar gravação"
                        },
                        if is_recording {
                            ToolbarButtonTone::Recording
                        } else {
                            ToolbarButtonTone::Normal
                        },
                        cx.listener(|this, _, _, cx| {
                            this.toggle_recording(cx);
                        }),
                    ))
                    .child(toolbar_icon_button(
                        SharedString::from(format!("smart-sizing-{conn_id}")),
                        IconName::Monitor,
                        if smart_sizing {
                            "Escala: Ajustado à janela"
                        } else {
                            "Escala: 1:1 (automático)"
                        },
                        if smart_sizing {
                            ToolbarButtonTone::Active
                        } else {
                            ToolbarButtonTone::Normal
                        },
                        cx.listener(|this, _, _, cx| {
                            this.toggle_smart_sizing(cx);
                        }),
                    ))
                    .when(is_disconnected, |el| {
                        el.child(toolbar_icon_button(
                            SharedString::from(format!("reconnect-{conn_id}")),
                            IconName::RefreshCw,
                            "Reconectar",
                            ToolbarButtonTone::Normal,
                            cx.listener(|this, _, _, cx| {
                                this.reconnect(cx);
                            }),
                        ))
                    })
                    .child({
                        let id = conn_id.clone();
                        let tx = self.app_tx.clone();
                        toolbar_icon_button(
                            SharedString::from(format!("fullscreen-{conn_id}")),
                            IconName::Maximize2,
                            "Tela cheia",
                            ToolbarButtonTone::Normal,
                            move |_, _, _| {
                                let _ = tx.try_send(AppEvent::ToggleSessionFullscreen(id.clone()));
                            },
                        )
                    })
                    .child({
                        let id = conn_id.clone();
                        let tx = self.app_tx.clone();
                        toolbar_icon_button(
                            SharedString::from(format!("undock-{conn_id}")),
                            IconName::ExternalLink,
                            "Abrir em janela separada",
                            ToolbarButtonTone::Normal,
                            move |_, _, _| {
                                let _ = tx.try_send(AppEvent::UndockSession(id.clone()));
                            },
                        )
                    })
                    .child({
                        let id = conn_id;
                        let tx = self.app_tx.clone();
                        toolbar_icon_button(
                            SharedString::from(format!("close-session-{id}")),
                            IconName::X,
                            "Desconectar e fechar aba",
                            ToolbarButtonTone::Danger,
                            move |_, _, _| {
                                let _ = tx.try_send(AppEvent::CloseSession(id.clone()));
                            },
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_fullscreen_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let conn_id = self.conn.id.clone();
        let is_detached = self.is_detached;
        let is_disconnected = matches!(self.status, SessionStatus::Disconnected(_));
        let is_recording = self.is_recording();
        let (dot_color, _) = status_badge_info(&self.status, self.frame_size);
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
            .top(px(4.))
            .left(px(0.))
            .right(px(0.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id(SharedString::from(format!("fs-pill-body-{conn_id}")))
                    .relative()
                    .left(px(clamped_offset))
                    .when(!is_dragging, |el| el.opacity(0.65).hover(|s| s.opacity(1.0)))
                    .when(is_dragging, |el| el.opacity(1.0))
                    .h(px(32.))
                    .pl(px(10.))
                    .pr(px(8.))
                    .rounded(px(8.))
                    .bg(theme::color_alpha(theme::BG_SLATE_900, 0.94))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SLATE_700))
                    .shadow_lg()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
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
                            .h(px(24.))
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
                                    .flex()
                                    .items_center()
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .whitespace_nowrap()
                                    .text_color(rgb(theme::TEXT_SLATE_500))
                                    .child("⋮⋮"),
                            )
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded_full()
                                    .bg(rgb(dot_color))
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .whitespace_nowrap()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_WHITE))
                                    .child(self.conn.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .whitespace_nowrap()
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .child(addr_label),
                            ),
                    )
                    .child(
                        div()
                            .w(px(1.))
                            .h(px(16.))
                            .bg(rgb(theme::BORDER_SLATE_700)),
                    )
                    .child(toolbar_icon_button(
                        SharedString::from(format!("fs-screenshot-{conn_id}")),
                        IconName::Camera,
                        "Capturar tela (PNG + área de transferência)",
                        ToolbarButtonTone::Normal,
                        cx.listener(|this, _, _, cx| {
                            this.take_screenshot(cx);
                        }),
                    ))
                    .child(toolbar_icon_button(
                        SharedString::from(format!("fs-record-{conn_id}")),
                        if is_recording {
                            IconName::CircleStop
                        } else {
                            IconName::Video
                        },
                        if is_recording {
                            "Parar gravação"
                        } else {
                            "Iniciar gravação"
                        },
                        if is_recording {
                            ToolbarButtonTone::Recording
                        } else {
                            ToolbarButtonTone::Normal
                        },
                        cx.listener(|this, _, _, cx| {
                            this.toggle_recording(cx);
                        }),
                    ))
                    .when(is_disconnected, |el| {
                        el.child(toolbar_icon_button(
                            SharedString::from(format!("fs-reconnect-{conn_id}")),
                            IconName::RefreshCw,
                            "Reconectar",
                            ToolbarButtonTone::Normal,
                            cx.listener(|this, _, _, cx| {
                                this.reconnect(cx);
                            }),
                        ))
                    })
                    .child(toolbar_icon_button(
                        SharedString::from(format!("fs-min-{conn_id}")),
                        IconName::Minus,
                        "Minimizar janela",
                        ToolbarButtonTone::Normal,
                        move |_, window, cx| {
                            keyboard_hook::clear_capture_for_session(&id_min);
                            window.minimize_window();
                            cx.stop_propagation();
                        },
                    ))
                    .child(toolbar_icon_button(
                        SharedString::from(format!("fs-exit-{conn_id}")),
                        IconName::Minimize2,
                        "Sair da tela cheia",
                        ToolbarButtonTone::Normal,
                        move |_, _, _| {
                            let _ = tx_fs.try_send(AppEvent::ToggleSessionFullscreen(id_fs.clone()));
                        },
                    ))
                    .when(is_detached, |el| {
                        el.child(toolbar_icon_button(
                            SharedString::from(format!("fs-redock-{conn_id}")),
                            IconName::ArrowDownLeft,
                            "Voltar para aba",
                            ToolbarButtonTone::Normal,
                            move |_, _, _| {
                                let _ = tx_dock.try_send(AppEvent::RedockSession(id_dock.clone()));
                            },
                        ))
                    })
                    .child({
                        let id = id_close;
                        toolbar_icon_button(
                            SharedString::from(format!("fs-close-{id}")),
                            IconName::X,
                            "Desconectar e fechar sessão",
                            ToolbarButtonTone::Danger,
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
        let entity_handle = cx.entity().downgrade();
        let smart_sizing = self.smart_sizing;
        let has_frame = self.current_frame.is_some();
        if has_frame {
            self.frame_painted = true;
        }

        let conn_id = self.conn.id.clone();
        let conn_name = self.conn.name.clone();
        let conn_host = format!("{}:{}", self.conn.host, self.conn.port);
        let status = self.status.clone();
        let current_frame = self.current_frame.clone();
        let is_fullscreen = self.is_fullscreen;
        let show_docked_toolbar = !self.is_detached && !is_fullscreen;

        let canvas_tracker = canvas(
            move |bounds, _, cx| {
                bounds_cell.set(bounds);
                if !smart_sizing {
                    let bw = f32::from(bounds.size.width).round().max(0.0) as u16;
                    let bh = f32::from(bounds.size.height).round().max(0.0) as u16;
                    let _ = entity_handle.update(cx, |session, cx| {
                        session.on_viewport_resized(bw, bh, cx);
                    });
                }
            },
            |_, _, _, _| {},
        )
        .size_full();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG_SLATE_950))
            .when(show_docked_toolbar, |el| el.child(self.render_docked_toolbar(cx)))
            .child(
                div()
                    .id(SharedString::from(format!("rdp-viewport-{conn_id}")))
                    .relative()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(0x000000))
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
                        cx.listener(|this, event: &MouseUpEvent, _, _| {
                            this.handle_mouse_up(event);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseUpEvent, _, _| {
                            this.handle_mouse_up(event);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseUpEvent, _, _| {
                            this.handle_mouse_up(event);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(|this, event: &MouseUpEvent, _, _| {
                            this.handle_mouse_up(event);
                        }),
                    )
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, _| {
                        this.handle_scroll_wheel(event);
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
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(canvas_tracker),
                    )
                    .when_some(current_frame, |el, frame| {
                        el.child(
                            div().size_full().child(
                                img(frame)
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                        )
                    })
                    .when(matches!(status, SessionStatus::Connecting) && !has_frame, |el| {
                        el.child(render_overlay_card(
                            IconName::Monitor,
                            theme::BLUE_400,
                            format!("Conectando a {conn_name}..."),
                            format!("Estabelecendo sessão IronRDP em {conn_host}"),
                            None,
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
                            let reconnect_id = conn_id.clone();
                            let close_id = conn_id.clone();
                            let tx_close = self.app_tx.clone();
                            el.child(render_overlay_card(
                                IconName::Monitor,
                                if is_error { theme::ROSE_400 } else { theme::AMBER_400 },
                                format!("Sessão encerrada — {conn_name}"),
                                reason,
                                Some(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(10.))
                                        .mt(px(4.))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "overlay-reconnect-{reconnect_id}"
                                                )))
                                                .h(px(34.))
                                                .px(px(14.))
                                                .rounded(px(6.))
                                                .bg(rgb(theme::BLUE_600))
                                                .hover(|s| s.bg(rgb(theme::BLUE_500)))
                                                .text_color(rgb(theme::TEXT_WHITE))
                                                .text_size(px(12.))
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.))
                                                .cursor_pointer()
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.reconnect(cx);
                                                }))
                                                .child(
                                                    Icon::new(IconName::RefreshCw)
                                                        .size(px(13.))
                                                        .text_color(rgb(theme::TEXT_WHITE)),
                                                )
                                                .child("Reconectar"),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "overlay-close-{close_id}"
                                                )))
                                                .h(px(34.))
                                                .px(px(14.))
                                                .rounded(px(6.))
                                                .bg(rgb(theme::BG_SLATE_800))
                                                .hover(|s| s.bg(rgb(theme::BG_SLATE_700)))
                                                .border_1()
                                                .border_color(rgb(theme::BORDER_SLATE_700))
                                                .text_color(rgb(theme::TEXT_SLATE_200))
                                                .text_size(px(12.))
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.))
                                                .cursor_pointer()
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .on_click(move |_, _, _| {
                                                    let _ = tx_close.try_send(
                                                        AppEvent::CloseSession(close_id.clone()),
                                                    );
                                                })
                                                .child("Fechar aba"),
                                        )
                                        .into_any_element(),
                                ),
                            ))
                        },
                    )
                    .when(is_fullscreen, |el| el.child(self.render_fullscreen_pill(cx)))
                    .when_some(self.capture_notice.clone(), |el, (msg, is_err)| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(14.))
                                .right(px(14.))
                                .px(px(12.))
                                .py(px(7.))
                                .rounded(px(8.))
                                .bg(if is_err {
                                    theme::color_alpha(theme::ROSE_950, 0.94)
                                } else {
                                    theme::color_alpha(theme::BG_SLATE_900, 0.94)
                                })
                                .border_1()
                                .border_color(if is_err {
                                    rgb(theme::ROSE_500)
                                } else {
                                    rgb(theme::EMERALD_400)
                                })
                                .shadow_lg()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .text_xs()
                                .text_color(if is_err {
                                    rgb(theme::ROSE_300)
                                } else {
                                    rgb(theme::TEXT_SLATE_100)
                                })
                                .child(
                                    Icon::new(if is_err {
                                        IconName::CircleAlert
                                    } else {
                                        IconName::Check
                                    })
                                    .size(px(13.))
                                    .text_color(if is_err {
                                        rgb(theme::ROSE_400)
                                    } else {
                                        rgb(theme::EMERALD_400)
                                    }),
                                )
                                .child(msg),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn is_modifier_key_name(key_lower: &str) -> bool {
    matches!(
        key_lower,
        "control" | "shift" | "alt" | "platform" | "super" | "meta" | "win" | "altgraph"
    )
}

fn status_badge_info(status: &SessionStatus, frame_size: (u32, u32)) -> (u32, String) {
    match status {
        SessionStatus::Connecting => (theme::AMBER_400, "Conectando...".to_string()),
        SessionStatus::Connected => {
            if frame_size.0 > 0 && frame_size.1 > 0 {
                (
                    theme::EMERALD_400,
                    format!("Conectado • {}×{}", frame_size.0, frame_size.1),
                )
            } else {
                (theme::EMERALD_400, "Conectado".to_string())
            }
        }
        SessionStatus::Disconnected(_) => (theme::ROSE_400, "Desconectado".to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarButtonTone {
    Normal,
    Active,
    Danger,
    Recording,
}

pub fn toolbar_icon_button(
    id: SharedString,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    tone: ToolbarButtonTone,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let tip: SharedString = tooltip.into();
    let (bg, hover_bg, border, icon_color) = match tone {
        ToolbarButtonTone::Normal => (
            rgb(theme::BG_SLATE_800).into(),
            rgb(theme::BG_SLATE_700).into(),
            rgb(theme::BORDER_SLATE_700),
            rgb(theme::TEXT_SLATE_300),
        ),
        ToolbarButtonTone::Active => (
            theme::color_alpha(theme::BLUE_600, 0.25),
            theme::color_alpha(theme::BLUE_600, 0.35),
            rgb(theme::BLUE_500),
            rgb(theme::BLUE_300),
        ),
        ToolbarButtonTone::Danger => (
            theme::color_alpha(theme::ROSE_600, 0.16),
            theme::color_alpha(theme::ROSE_600, 0.30),
            theme::color_alpha(theme::ROSE_500, 0.35).into(),
            rgb(theme::ROSE_300),
        ),
        ToolbarButtonTone::Recording => (
            theme::color_alpha(theme::RED_600, 0.32),
            theme::color_alpha(theme::RED_600, 0.45),
            rgb(theme::ROSE_500),
            rgb(theme::ROSE_400),
        ),
    };

    div()
        .id(id)
        .w(px(28.))
        .h(px(24.))
        .rounded(px(5.))
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(on_click)
        .child(Icon::new(icon).size(px(13.)).text_color(icon_color))
        .into_any_element()
}

fn render_overlay_card(
    icon: IconName,
    icon_color: u32,
    title: String,
    subtitle: String,
    actions: Option<AnyElement>,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .bg(theme::color_alpha(theme::BG_SHELL, 0.82))
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.))
        .child(
            div()
                .max_w(px(460.))
                .w_full()
                .p(px(24.))
                .rounded(px(12.))
                .bg(rgb(theme::BG_CARD))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_700))
                .shadow_xl()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(44.))
                        .rounded(px(10.))
                        .bg(theme::color_alpha(icon_color, 0.14))
                        .border_1()
                        .border_color(theme::color_alpha(icon_color, 0.35))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(22.)).text_color(rgb(icon_color))),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_WHITE))
                        .text_center()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .text_center()
                        .child(subtitle),
                )
                .when_some(actions, |el, act| el.child(act)),
        )
        .into_any_element()
}

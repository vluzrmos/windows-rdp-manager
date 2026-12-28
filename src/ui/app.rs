use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::TitleBar;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, div, px,
};

use crate::build_info;
use crate::models::{
    AppSettings, AutoConnectMode, DEFAULT_RDP_PORT, PingResult, RdpConnection, ScreenMode,
    ThemePreference, WindowKey, WindowSize,
};
use crate::platform::single_instance::CliArgs;
use crate::platform::tray::TrayController;
use crate::platform::{AppEvent, NavigateTarget, autostart, jump_list, keyboard_hook, window_control};
use crate::services::audio;
use crate::services::ironrdp_session::SessionStatus;
use crate::services::ping;
use crate::services::storage::{StorageService, now_ms};
use crate::services::updater::{self, ReleaseInfo, UpdateStatus};
use crate::ui::actions::{CloseModal, FocusSearch, NewConnection, QuitApp, RefreshPing};
use crate::ui::connection_grid::{
    filter_and_sort_connections, render_connection_grid, render_empty_state,
};
use crate::ui::connection_list::render_connection_list;
use crate::ui::detached_window::{DetachedSessionWindow, session_window_title};
use crate::ui::header::{CONTENT_PADDING, render_header};
use crate::ui::rdp_session::RdpSession;
use crate::ui::modals::about_modal::render_about_modal;
use crate::ui::modals::connection_modal::{ConnectionModalState, render_connection_modal};
use crate::ui::modals::delete_confirm_modal::render_delete_confirm_modal;
use crate::ui::modals::export_import_modal::{
    ExportImportModalState, render_export_import_modal,
};
use crate::ui::modals::password_modal::{PasswordModalState, render_password_modal};
use crate::ui::modals::settings_modal::{SettingsModalState, render_settings_modal};
use crate::ui::modals::update_modal::render_update_modal;
use crate::ui::sidebar::render_sidebar;
use crate::ui::theme;
use crate::ui::title_bar::{TITLE_BAR_HEIGHT, render_title_bar};
use crate::ui::toast::{ToastKind, ToastMessage, render_toast};
use crate::ui::window_size::{
    DETACHED_MIN_SIZE, available_area, opening_bounds, opening_size, to_gpui_size,
    track_window_size,
};

pub const GROUP_ALL: &str = "ALL";
pub const GROUP_FAVORITES: &str = "FAVORITES";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveTab {
    Connections,
    Session(String),
}

pub struct RdpManagerApp {
    pub storage: Arc<StorageService>,
    pub app_tx: async_channel::Sender<AppEvent>,
    pub tray: Option<TrayController>,
    pub is_quitting: bool,

    pub connections: Vec<RdpConnection>,
    pub settings: AppSettings,
    pub selected_group: String,
    pub selected_tag: Option<String>,
    pub show_all_tags: bool,
    pub search_query: String,
    pub search_input: Entity<InputState>,
    pub view_mode: ViewMode,

    // Embedded RDP Tabs & Detached Windows
    pub active_tab: ActiveTab,
    pub sessions: HashMap<String, Entity<RdpSession>>,
    pub docked_tabs: Vec<String>,
    pub tab_scroll: ScrollHandle,
    pub detached_windows: HashMap<String, WindowHandle<DetachedSessionWindow>>,
    pub connecting_ids: HashSet<String>,

    ping_results: HashMap<String, PingResult>,
    pub is_checking_ping: bool,
    pub open_card_menu_id: Option<String>,

    // Modals
    pub connection_modal: Option<ConnectionModalState>,
    pub password_modal: Option<PasswordModalState>,
    pub export_import_modal: Option<ExportImportModalState>,
    pub settings_modal: Option<SettingsModalState>,
    pub is_about_open: bool,
    pub is_update_modal_open: bool,
    pub connection_to_delete: Option<String>,

    // Auto-update
    pub update_status: UpdateStatus,
    update_timer_gen: u64,
    started_hidden: bool,

    // Toast & Timers
    pub toast: Option<ToastMessage>,
    toast_seq: u64,
    ping_timer_gen: u64,
    focus_handle: FocusHandle,
    /// Prende o Tab dentro do diálogo aberto.
    modal_focus: FocusHandle,
    modal_was_open: bool,
    _subscriptions: Vec<Subscription>,
}

/// Inclui sempre a porta, ao contrário do endereço mostrado na tela.
fn ping_key(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

impl RdpManagerApp {
    pub fn new(
        storage: Arc<StorageService>,
        app_tx: async_channel::Sender<AppEvent>,
        tray: Option<TrayController>,
        event_rx: async_channel::Receiver<AppEvent>,
        cli: CliArgs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connections = storage.get_connections();
        let settings = storage.get_settings();
        audio::apply_audio_devices(&settings);

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Buscar conexões")
        });

        let sub = cx.subscribe(&search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = state.read(cx).value().to_string();
                cx.notify();
            }
        });

        let opened_size = opening_size(&storage, &WindowKey::Main, cx);
        let size_tracking =
            track_window_size(storage.clone(), WindowKey::Main, opened_size, window, cx);

        let theme_tracking =
            cx.observe_window_appearance(window, |_, _, cx| theme::sync_with_system(cx));
        // O Windows não avisa quando só a cor de destaque muda.
        let accent_tracking =
            cx.observe_window_activation(window, |_, _, cx| theme::sync_with_system(cx));
        // Sem foco na janela, os atalhos deixariam de funcionar quando o controle focado some.
        let focus_tracking = cx.on_focus_lost(window, |this, window, cx| {
            let focus = match &this.active_tab {
                ActiveTab::Session(id) => this
                    .sessions
                    .get(id)
                    .map(|session| session.read(cx).focus_handle.clone()),
                ActiveTab::Connections => None,
            };
            window.focus(&focus.unwrap_or_else(|| this.focus_handle.clone()), cx);
        });

        window_control::set_dark_frame(window, theme::palette(cx).dark);

        let focus_handle = cx.focus_handle();
        if !cli.hidden {
            window.focus(&focus_handle, cx);
        }

        let mut app = Self {
            storage,
            app_tx,
            tray,
            is_quitting: false,
            connections,
            settings,
            selected_group: GROUP_ALL.to_string(),
            selected_tag: None,
            show_all_tags: false,
            search_query: String::new(),
            search_input,
            view_mode: ViewMode::Grid,
            active_tab: ActiveTab::Connections,
            sessions: HashMap::new(),
            docked_tabs: Vec::new(),
            tab_scroll: ScrollHandle::new(),
            detached_windows: HashMap::new(),
            connecting_ids: HashSet::new(),
            ping_results: HashMap::new(),
            is_checking_ping: false,
            open_card_menu_id: None,
            connection_modal: None,
            password_modal: None,
            export_import_modal: None,
            settings_modal: None,
            is_about_open: false,
            is_update_modal_open: false,
            connection_to_delete: None,
            update_status: UpdateStatus::Idle,
            update_timer_gen: 0,
            started_hidden: cli.hidden,
            toast: None,
            toast_seq: 0,
            ping_timer_gen: 0,
            focus_handle,
            modal_focus: cx.focus_handle(),
            modal_was_open: false,
            _subscriptions: vec![
                sub,
                size_tracking,
                theme_tracking,
                accent_tracking,
                focus_tracking,
            ],
        };

        app.sync_jump_list_and_tray();

        // Ping inicial se configurado
        if app.settings.auto_check_ping
            && !app.settings.disable_ping_status
            && !app.connections.is_empty()
        {
            app.trigger_batch_ping(cx);
        }
        app.restart_auto_ping_timer(cx);

        // Limpa temporários de atualizações anteriores e inicia verificação de updates
        cx.background_executor()
            .spawn(async {
                updater::cleanup_old_update_files();
            })
            .detach();
        app.restart_auto_update_timer(true, cx);

        // Escuta eventos da bandeja e do Named Pipe (single instance)
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            while let Ok(evt) = event_rx.recv().await {
                let _ = cx.update_window(window_handle, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| {
                        app.handle_platform_event(evt, window, cx);
                    });
                });
            }
        })
        .detach();

        // Ações iniciais (auto-connect e CLI) executam no próximo tick após a janela ter HWND e viewport válidos.
        let cli_connect = cli.connect_id.clone();
        let cli_new = cli.new_connection;
        let auto_targets: Vec<(String, AutoConnectMode)> = app
            .connections
            .iter()
            .filter(|c| c.auto_connect && !c.is_inactive)
            .map(|c| (c.id.clone(), c.auto_connect_mode))
            .collect();
        let allow_main_fs = !cli.hidden;
        if !auto_targets.is_empty() || cli_connect.is_some() || cli_new {
            cx.spawn(async move |this, cx| {
                let _ = cx.update_window(window_handle, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| {
                        for (id, mode) in auto_targets {
                            if cli_connect.as_deref() == Some(id.as_str()) {
                                continue;
                            }
                            app.connect_with_mode(&id, mode, allow_main_fs, window, cx);
                        }
                        if let Some(id) = cli_connect {
                            app.connect_by_id(&id, window, cx);
                        } else if cli_new {
                            app.open_new_connection_modal(window, cx);
                        }
                    });
                });
            })
            .detach();
        }

        app
    }

    fn handle_platform_event(
        &mut self,
        evt: AppEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match evt {
            AppEvent::ShowMainWindow => {
                self.restore_window(window);
                cx.notify();
            }
            AppEvent::ConnectById(id) => {
                if self.connections.iter().any(|c| c.id == id) {
                    self.connect_by_id(&id, window, cx);
                } else {
                    self.restore_window(window);
                }
                cx.notify();
            }
            AppEvent::Navigate(target) => {
                self.restore_window(window);
                if matches!(self.active_tab, ActiveTab::Session(_)) {
                    self.select_tab(ActiveTab::Connections, window, cx);
                }
                match target {
                    NavigateTarget::Settings => self.open_settings_modal(window, cx),
                    NavigateTarget::Connections => {
                        self.settings_modal = None;
                        self.connection_modal = None;
                        self.selected_group = GROUP_ALL.to_string();
                        self.selected_tag = None;
                        cx.notify();
                    }
                    NavigateTarget::NewConnection => {
                        self.settings_modal = None;
                        self.open_new_connection_modal(window, cx);
                    }
                }
            }
            AppEvent::UndockSession(id) => {
                self.undock_session(&id, window, cx);
            }
            AppEvent::RedockSession(id) => {
                self.redock_session(&id, window, cx);
            }
            AppEvent::ToggleSessionFullscreen(id) => {
                self.toggle_session_fullscreen(&id, window, cx);
            }
            AppEvent::CloseSession(id) => {
                self.close_session(&id, window, cx);
            }
            AppEvent::Quit => {
                self.is_quitting = true;
                self.tray.take();
                self.disconnect_all_sessions(cx);
                cx.quit();
            }
        }
    }

    pub fn restore_window(&self, window: &mut Window) {
        if let Some(hwnd) = window_control::hwnd_from_window(window) {
            window_control::show_and_focus_window(hwnd);
        }
        window.activate_window();
    }

    pub fn handle_titlebar_minimize(&self, window: &mut Window) {
        if self.settings.minimize_to_tray {
            if let Some(hwnd) = window_control::hwnd_from_window(window) {
                window_control::hide_window(hwnd);
            }
        } else {
            window.minimize_window();
        }
    }

    pub fn handle_titlebar_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.minimize_to_tray && self.settings.close_to_tray && !self.is_quitting {
            if let Some(hwnd) = window_control::hwnd_from_window(window) {
                window_control::hide_window(hwnd);
            }
        } else {
            self.is_quitting = true;
            self.tray.take();
            window.remove_window();
            cx.quit();
        }
    }

    pub fn show_toast(&mut self, text: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toast = Some(ToastMessage {
            id,
            text: text.into(),
            kind,
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3500))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.toast.as_ref().is_some_and(|t| t.id == id) {
                    app.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn reload_data(&mut self, cx: &mut Context<Self>) {
        self.connections = self.storage.get_connections();
        self.settings = self.storage.get_settings();
        audio::apply_audio_devices(&self.settings);
        self.sync_jump_list_and_tray();
        self.restart_auto_ping_timer(cx);
        self.restart_auto_update_timer(false, cx);
        cx.notify();
    }

    fn sync_jump_list_and_tray(&mut self) {
        if let Some(tray) = &mut self.tray {
            let _ = tray.update_menu(&self.connections);
        }
        let conns = self.connections.clone();
        std::thread::spawn(move || {
            let _ = jump_list::update_jump_list(&conns);
        });
    }

    fn existing_groups(&self) -> Vec<String> {
        self.connections
            .iter()
            .map(|c| c.effective_group().to_string())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn open_new_connection_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        keyboard_hook::clear_all_capture();
        let groups = self.existing_groups();
        let default_group = self.settings.default_group.clone();
        self.connection_modal = Some(ConnectionModalState::new(
            None,
            groups,
            &default_group,
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn open_edit_connection_modal(
        &mut self,
        conn: RdpConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = self.existing_groups();
        let default_group = self.settings.default_group.clone();
        self.connection_modal = Some(ConnectionModalState::new(
            Some(&conn),
            groups,
            &default_group,
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn open_duplicate_connection_modal(
        &mut self,
        mut conn: RdpConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        conn.id.clear();
        conn.name = format!("{} (Cópia)", conn.name);
        conn.created_at = 0;
        conn.updated_at = 0;
        conn.last_connected_at = None;
        let groups = self.existing_groups();
        let default_group = self.settings.default_group.clone();
        self.connection_modal = Some(ConnectionModalState::new(
            Some(&conn),
            groups,
            &default_group,
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn open_password_modal(&mut self, conn: RdpConnection, cx: &mut Context<Self>) {
        let storage = self.storage.clone();
        let conn_id = conn.id.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.get_decrypted_password(&conn_id) })
                .await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(pwd) => {
                    app.password_modal = Some(PasswordModalState::new(conn, pwd));
                    cx.notify();
                }
                Err(err) => {
                    app.show_toast(
                        format!("Erro ao descriptografar senha: {err}"),
                        ToastKind::Error,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub fn open_export_import_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export_import_modal = Some(ExportImportModalState::new(window, cx));
        cx.notify();
    }

    pub fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        keyboard_hook::clear_all_capture();
        self.settings_modal = Some(SettingsModalState::from_settings(&self.settings, window, cx));
        cx.spawn(async move |this, cx| {
            let devices = cx
                .background_executor()
                .spawn(async { audio::list_audio_devices() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(modal) = &mut app.settings_modal {
                    modal.audio_devices = Some(devices);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_about_modal(&mut self, cx: &mut Context<Self>) {
        self.is_about_open = true;
        cx.notify();
    }

    pub fn submit_save_connection(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &mut self.connection_modal else {
            return;
        };
        let built = match modal.build_connection(cx) {
            Ok(c) => c,
            Err(msg) => {
                modal.validation_error = Some(msg);
                cx.notify();
                return;
            }
        };

        match self.storage.save_connection(built) {
            Ok(saved) => {
                if let Some(existing_session) = self.sessions.get(&saved.id).cloned() {
                    let updated_conn = saved.clone();
                    existing_session.update(cx, |s, cx| s.update_connection_metadata(updated_conn, cx));
                }
                if let Some(pos) = self.connections.iter().position(|c| c.id == saved.id) {
                    self.connections[pos] = saved;
                } else {
                    self.connections.push(saved);
                }
                self.connection_modal = None;
                self.sync_jump_list_and_tray();
                self.restart_auto_ping_timer(cx);
                self.show_toast("Perfil salvo com sucesso!", ToastKind::Success, cx);
            }
            Err(err) => {
                if let Some(m) = &mut self.connection_modal {
                    m.validation_error = Some(format!("Erro ao salvar: {err}"));
                }
                cx.notify();
            }
        }
    }

    pub fn toggle_favorite(&mut self, conn: &RdpConnection, cx: &mut Context<Self>) {
        let mut updated = conn.clone();
        updated.is_favorite = !updated.is_favorite;
        if let Ok(saved) = self.storage.save_connection(updated) {
            if let Some(pos) = self.connections.iter().position(|c| c.id == saved.id) {
                self.connections[pos] = saved;
            }
            self.sync_jump_list_and_tray();
            cx.notify();
        }
    }

    pub fn toggle_inactive(&mut self, conn: &RdpConnection, cx: &mut Context<Self>) {
        let mut updated = conn.clone();
        updated.is_inactive = !updated.is_inactive;
        let now_inactive = updated.is_inactive;
        if let Ok(saved) = self.storage.save_connection(updated) {
            if let Some(pos) = self.connections.iter().position(|c| c.id == saved.id) {
                self.connections[pos] = saved;
            }
            self.sync_jump_list_and_tray();
            self.restart_auto_ping_timer(cx);
            if now_inactive {
                self.show_toast("Conexão marcada como inativa.", ToastKind::Info, cx);
            } else {
                self.show_toast("Conexão reativada.", ToastKind::Success, cx);
                if self.settings.auto_check_ping && !self.settings.disable_ping_status {
                    self.trigger_batch_ping(cx);
                }
            }
            cx.notify();
        }
    }

    pub fn request_delete_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.settings.confirm_before_delete {
            self.connection_to_delete = Some(id.to_string());
            cx.notify();
        } else {
            self.execute_delete(id, cx);
        }
    }

    pub fn execute_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.storage.delete_connection(id).unwrap_or(false) {
            let _ = self.storage.forget_connection_window_size(id);
            self.connections.retain(|c| c.id != id);
            self.sync_jump_list_and_tray();
            self.restart_auto_ping_timer(cx);
            self.show_toast("Conexão excluída.", ToastKind::Info, cx);
        }
        self.connection_to_delete = None;
        cx.notify();
    }

    pub fn select_tab(&mut self, tab: ActiveTab, window: &mut Window, cx: &mut Context<Self>) {
        self.active_tab = tab.clone();
        if let ActiveTab::Session(id) = &tab {
            if let Some(index) = self.docked_tabs.iter().position(|t| t == id) {
                self.tab_scroll.scroll_to_item(index);
            }
            if let Some(session) = self.sessions.get(id) {
                let focus = session.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
            }
        } else {
            keyboard_hook::clear_all_capture();
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn open_detached_window(
        &mut self,
        id: &str,
        session: Entity<RdpSession>,
        start_fullscreen: bool,
        cx: &mut Context<Self>,
    ) {
        let mut opened_size =
            opening_size(&self.storage, &WindowKey::Connection(id.to_string()), cx);
        // Ao sair da tela cheia a janela volta ao tamanho normal, não maximizada.
        opened_size.maximized &= !start_fullscreen;
        let title = session_window_title(&session.read(cx).conn);
        let options = WindowOptions {
            window_bounds: Some(if start_fullscreen {
                WindowBounds::Fullscreen(Bounds::centered(None, to_gpui_size(opened_size), cx))
            } else {
                opening_bounds(opened_size, cx)
            }),
            window_min_size: Some(to_gpui_size(DETACHED_MIN_SIZE)),
            show: true,
            focus: true,
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };
        let session_id = id.to_string();
        let app_tx = self.app_tx.clone();
        let storage = self.storage.clone();
        match cx.open_window(options, |win, cx| {
            cx.new(|cx| {
                let key = WindowKey::Connection(session_id.clone());
                let size_tracking = track_window_size(storage, key, opened_size, win, cx);
                DetachedSessionWindow::new(
                    session_id.clone(),
                    session,
                    start_fullscreen,
                    app_tx,
                    size_tracking,
                    win,
                    cx,
                )
            })
        }) {
            Ok(win_handle) => {
                self.detached_windows.insert(id.to_string(), win_handle);
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao abrir janela desacoplada: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
    }

    /// Resolução inicial da sessão remota para o tamanho com que a janela destacada vai abrir.
    fn detached_viewport(&self, id: &str, cx: &Context<Self>) -> (u16, u16) {
        const CHROME_HEIGHT: u32 = TITLE_BAR_HEIGHT as u32;
        let opened = opening_size(&self.storage, &WindowKey::Connection(id.to_string()), cx);
        let WindowSize { width, height, .. } = opened;
        let (w, h) = available_area(cx)
            .filter(|_| opened.maximized)
            .unwrap_or((width, height));
        let to_u16 = |v: u32| v.min(u16::MAX as u32) as u16;
        (to_u16(w), to_u16(h.saturating_sub(CHROME_HEIGHT)))
    }

    pub fn connect_by_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.connect_with_mode(id, AutoConnectMode::ProfileDefault, true, window, cx);
    }

    pub fn connect_with_mode(
        &mut self,
        id: &str,
        mode: AutoConnectMode,
        allow_main_fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(conn) = self.connections.iter().find(|c| c.id == id).cloned() else {
            self.show_toast("Conexão não encontrada", ToastKind::Error, cx);
            return;
        };

        if conn.is_inactive {
            self.show_toast(
                "Esta conexão está inativa. Reative-a para conectar.",
                ToastKind::Info,
                cx,
            );
            return;
        }

        let resolved = mode.resolve(
            conn.display.screen_mode,
            self.settings.always_dock_connections,
        );

        // Reutiliza ou foca sessão já existente
        if let Some(existing) = self.sessions.get(id).cloned() {
            if let Some(win_handle) = self.detached_windows.get(id).cloned() {
                let _ = win_handle.update(cx, |win, w, cx| {
                    if let Some(hwnd) = window_control::hwnd_from_window(w) {
                        window_control::show_and_focus_window(hwnd);
                    }
                    w.activate_window();
                    if matches!(win.session.read(cx).status, SessionStatus::Disconnected(_)) {
                        win.session.update(cx, |s, cx| s.reconnect(cx));
                    }
                });
            } else {
                if !self.docked_tabs.iter().any(|t| t == id) {
                    self.docked_tabs.push(id.to_string());
                }
                self.select_tab(ActiveTab::Session(id.to_string()), window, cx);
                if allow_main_fullscreen {
                    self.restore_window(window);
                }
                if matches!(existing.read(cx).status, SessionStatus::Disconnected(_)) {
                    existing.update(cx, |s, cx| s.reconnect(cx));
                }
                if resolved == AutoConnectMode::Fullscreen && allow_main_fullscreen {
                    self.undock_session_with_fullscreen(id, true, window, cx);
                }
            }
            cx.notify();
            return;
        }

        let target_mode = if resolved == AutoConnectMode::Fullscreen && !allow_main_fullscreen {
            AutoConnectMode::Tab
        } else {
            resolved
        };

        let session = cx.new(|cx| {
            RdpSession::new(conn.clone(), self.app_tx.clone(), self.storage.clone(), cx)
        });
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        self.sessions.insert(conn.id.clone(), session.clone());
        self.connecting_ids.insert(conn.id.clone());

        let initial_viewport = match target_mode {
            AutoConnectMode::Detached | AutoConnectMode::Fullscreen => {
                let start_fs = target_mode == AutoConnectMode::Fullscreen
                    || conn.display.screen_mode == ScreenMode::Fullscreen;
                let size = if start_fs {
                    window_control::hwnd_from_window(window)
                        .and_then(window_control::current_monitor_size)
                        .unwrap_or((1920, 1080))
                } else {
                    self.detached_viewport(id, cx)
                };
                session.update(cx, |s, cx| {
                    s.is_detached = true;
                    s.is_fullscreen = start_fs;
                    cx.notify();
                });
                self.open_detached_window(&conn.id, session.clone(), start_fs, cx);
                if self.settings.minimize_to_tray_on_connect && allow_main_fullscreen {
                    self.handle_titlebar_minimize(window);
                }
                size
            }
            AutoConnectMode::Tab | AutoConnectMode::ProfileDefault => {
                if !self.docked_tabs.iter().any(|t| t == &conn.id) {
                    self.docked_tabs.push(conn.id.clone());
                }
                self.select_tab(ActiveTab::Session(conn.id.clone()), window, cx);
                if allow_main_fullscreen {
                    self.restore_window(window);
                }
                let vp = window.viewport_size();
                let vw = (f32::from(vp.width) - 24.0).max(800.0).min(u16::MAX as f32) as u16;
                let vh = (f32::from(vp.height) - TITLE_BAR_HEIGHT).max(500.0).min(u16::MAX as f32) as u16;
                (vw, vh)
            }
        };

        cx.notify();

        let storage = self.storage.clone();
        let conn_id_bg = conn.id.clone();
        let session_bg = session.downgrade();
        cx.spawn(async move |this, cx| {
            let storage_pwd = storage.clone();
            let id_pwd = conn_id_bg.clone();
            let password = cx
                .background_executor()
                .spawn(async move {
                    storage_pwd
                        .get_decrypted_password(&id_pwd)
                        .map(|z| z.to_string())
                        .unwrap_or_default()
                })
                .await;

            let _ = session_bg.update(cx, |s, cx| {
                s.set_password_and_connect(password, initial_viewport, cx);
            });

            let id_touch = conn_id_bg.clone();
            let touched_ok = cx
                .background_executor()
                .spawn(async move { storage.update_last_connected(&id_touch).is_ok() })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.connecting_ids.remove(&conn_id_bg);
                if touched_ok {
                    if let Some(c) = app.connections.iter_mut().find(|c| c.id == conn_id_bg) {
                        c.last_connected_at = Some(now_ms());
                    }
                    app.sync_jump_list_and_tray();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn undock_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.undock_session_with_fullscreen(id, false, window, cx);
    }

    pub fn undock_session_with_fullscreen(
        &mut self,
        id: &str,
        start_fullscreen: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.sessions.get(id).cloned() else {
            return;
        };
        if let Some(win_handle) = self.detached_windows.get(id).cloned() {
            if start_fullscreen {
                let _ = win_handle.update(cx, |win, w, cx| {
                    win.enter_fullscreen(w, cx);
                });
            }
            return;
        }
        keyboard_hook::clear_capture_for_session(id);
        self.docked_tabs.retain(|t| t != id);
        if matches!(&self.active_tab, ActiveTab::Session(active_id) if active_id == id) {
            self.active_tab = self
                .docked_tabs
                .last()
                .cloned()
                .map(ActiveTab::Session)
                .unwrap_or(ActiveTab::Connections);
        }
        session.update(cx, |s, cx| {
            s.is_detached = true;
            s.is_fullscreen = start_fullscreen;
            cx.notify();
        });
        self.open_detached_window(id, session, start_fullscreen, cx);
        cx.notify();
    }

    pub fn redock_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.get(id).cloned() else {
            return;
        };
        keyboard_hook::clear_capture_for_session(id);
        if let Some(win_handle) = self.detached_windows.remove(id) {
            let _ = win_handle.update(cx, |win, detached_window, _| {
                win.reattaching = true;
                detached_window.remove_window();
            });
        }
        session.update(cx, |s, cx| {
            s.is_detached = false;
            s.is_fullscreen = false;
            cx.notify();
        });
        if !self.docked_tabs.iter().any(|t| t == id) {
            self.docked_tabs.push(id.to_string());
        }
        self.restore_window(window);
        self.select_tab(ActiveTab::Session(id.to_string()), window, cx);
    }

    pub fn toggle_session_fullscreen(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(win_handle) = self.detached_windows.get(id).cloned() {
            let _ = win_handle.update(cx, |win, detached_window, cx| {
                win.toggle_fullscreen(detached_window, cx);
            });
            return;
        }
        if self.sessions.contains_key(id) {
            self.undock_session_with_fullscreen(id, true, window, cx);
        }
    }

    pub fn close_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        keyboard_hook::clear_capture_for_session(id);
        if let Some(win_handle) = self.detached_windows.remove(id) {
            let _ = win_handle.update(cx, |win, detached_window, _| {
                win.reattaching = true;
                detached_window.remove_window();
            });
        }
        if let Some(session) = self.sessions.remove(id) {
            session.update(cx, |s, cx| s.disconnect(cx));
        }
        self.connecting_ids.remove(id);
        self.docked_tabs.retain(|t| t != id);
        if matches!(&self.active_tab, ActiveTab::Session(active_id) if active_id == id) {
            let next_tab = self
                .docked_tabs
                .last()
                .cloned()
                .map(ActiveTab::Session)
                .unwrap_or(ActiveTab::Connections);
            self.select_tab(next_tab, window, cx);
        } else {
            cx.notify();
        }

        if self.sessions.is_empty()
            && self.settings.auto_update_enabled
            && self.settings.auto_update_in_background
            && let UpdateStatus::ReadyToInstall { release, file_path } = self.update_status.clone()
        {
            self.apply_downloaded_update(release, file_path, self.started_hidden, cx);
        }
    }

    pub fn disconnect_all_sessions(&mut self, cx: &mut Context<Self>) {
        keyboard_hook::clear_all_capture();
        for (_, win_handle) in self.detached_windows.drain() {
            let _ = win_handle.update(cx, |win, detached_window, _| {
                win.reattaching = true;
                detached_window.remove_window();
            });
        }
        for (_, session) in self.sessions.drain() {
            session.update(cx, |s, _| s.sync_disconnect());
        }
        self.docked_tabs.clear();
        self.connecting_ids.clear();
        self.active_tab = ActiveTab::Connections;
    }

    pub fn test_modal_ping(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &mut self.connection_modal else {
            return;
        };
        let host = modal.host_input.read(cx).value().trim().to_string();
        if host.is_empty() {
            return;
        }
        let port = modal
            .port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_RDP_PORT);

        modal.ping_testing = true;
        modal.ping_result = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { ping::check_port(&host, port, 2000) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(m) = &mut app.connection_modal {
                    m.ping_testing = false;
                    m.ping_result = Some(res);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn trigger_batch_ping(&mut self, cx: &mut Context<Self>) {
        if self.settings.disable_ping_status || self.connections.is_empty() || self.is_checking_ping
        {
            return;
        }

        let mut unique: HashMap<String, (String, u16)> = HashMap::new();
        for c in &self.connections {
            if c.is_inactive {
                continue;
            }
            let port = c.effective_port();
            unique.insert(ping_key(&c.host, port), (c.host.clone(), port));
        }
        let targets: Vec<(String, u16)> = unique.into_values().collect();
        if targets.is_empty() {
            return;
        }

        self.is_checking_ping = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move { ping::check_batch(targets, 2000) })
                .await;
            let _ = this.update(cx, |app, cx| {
                for r in results {
                    app.add_ping_result(r);
                }
                app.is_checking_ping = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn add_ping_result(&mut self, result: PingResult) {
        self.ping_results
            .insert(ping_key(&result.host, result.port), result);
    }

    pub fn ping_result(&self, conn: &RdpConnection) -> Option<&PingResult> {
        self.ping_results
            .get(&ping_key(&conn.host, conn.effective_port()))
    }

    fn restart_auto_ping_timer(&mut self, cx: &mut Context<Self>) {
        self.ping_timer_gen += 1;
        let timer_gen = self.ping_timer_gen;

        if !self.settings.auto_check_ping
            || self.settings.disable_ping_status
            || self.connections.is_empty()
        {
            return;
        }

        let mins = self.settings.ping_interval_minutes.max(1) as u64;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(mins * 60))
                    .await;
                let keep_going = this
                    .update(cx, |app, cx| {
                        if app.ping_timer_gen != timer_gen {
                            return false;
                        }
                        app.trigger_batch_ping(cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn restart_auto_update_timer(&mut self, check_on_startup: bool, cx: &mut Context<Self>) {
        self.update_timer_gen += 1;
        let timer_gen = self.update_timer_gen;

        // Em desenvolvimento a atualização automática instalaria a versão publicada.
        if cfg!(debug_assertions) || !self.settings.auto_check_updates {
            return;
        }

        // O timer só acorda de hora em hora para conferir a janela de 12h persistida em
        // `update_state.json`; a requisição em si só acontece quando a janela expira.
        let tick = Duration::from_secs(updater::UPDATE_TIMER_TICK_SECS);
        let startup_delay =
            Duration::from_secs(updater::startup_check_delay_secs(std::process::id()));

        cx.spawn(async move |this, cx| {
            let mut wait = if check_on_startup { startup_delay } else { tick };
            loop {
                cx.background_executor().timer(wait).await;
                wait = tick;
                let keep_going = this
                    .update(cx, |app, cx| {
                        if app.update_timer_gen != timer_gen || !app.settings.auto_check_updates {
                            return false;
                        }
                        app.check_for_updates(false, cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    /// Verifica atualizações. `manual = true` ignora a janela de 12h e o backoff do agendamento
    /// (o backoff ainda impede chamadas à `api.github.com`).
    pub fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_status.is_busy()
            || matches!(self.update_status, UpdateStatus::ReadyToInstall { .. })
        {
            if manual && self.update_status.release().is_some() {
                self.is_update_modal_open = true;
                cx.notify();
            }
            return;
        }

        if !manual {
            let state = self.storage.get_update_check_state();
            if !updater::should_auto_check(&state, updater::now_unix_secs()) {
                return;
            }
        }

        self.update_status = UpdateStatus::Checking;
        cx.notify();

        let current_version = build_info::APP_VERSION;
        let storage = self.storage.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut state = storage.get_update_check_state();
                    let res = updater::check_latest_release(
                        current_version,
                        &mut state,
                        updater::now_unix_secs(),
                    );
                    if let Err(err) = storage.save_update_check_state(&state) {
                        eprintln!("[updater] falha ao salvar estado da verificação: {err}");
                    }
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| match result {
                Ok(Some(release)) => {
                    let silent_bg = !manual
                        && app.settings.auto_update_enabled
                        && app.settings.auto_update_in_background;
                    if silent_bg {
                        app.start_download_update(release, true, cx);
                    } else {
                        let ver = release.version.clone();
                        app.update_status = UpdateStatus::Available(release);
                        app.is_update_modal_open = true;
                        app.show_toast(
                            format!("Nova versão v{ver} disponível!"),
                            ToastKind::Info,
                            cx,
                        );
                    }
                }
                Ok(None) => {
                    app.update_status = UpdateStatus::UpToDate;
                    if manual {
                        app.show_toast(
                            "Você já está usando a versão mais recente.",
                            ToastKind::Success,
                            cx,
                        );
                    } else {
                        cx.notify();
                    }
                }
                Err(err) => {
                    app.update_status = UpdateStatus::Error(err.clone());
                    if manual {
                        app.show_toast(
                            format!("Erro ao verificar atualizações: {err}"),
                            ToastKind::Error,
                            cx,
                        );
                    } else {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn confirm_and_install_update(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        match self.update_status.clone() {
            UpdateStatus::ReadyToInstall { release, file_path } => {
                self.apply_downloaded_update(release, file_path, false, cx);
            }
            UpdateStatus::Available(release) => {
                self.start_download_update(release, false, cx);
            }
            _ => {}
        }
    }

    fn start_download_update(
        &mut self,
        release: ReleaseInfo,
        auto_apply_silent: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_status = UpdateStatus::Downloading {
            release: release.clone(),
            downloaded: 0,
            total: release.asset_size,
        };
        cx.notify();

        let (prog_tx, prog_rx) = async_channel::unbounded::<(u64, u64)>();
        let rel_for_progress = release.clone();
        cx.spawn(async move |this, cx| {
            while let Ok((downloaded, total)) = prog_rx.recv().await {
                let updated = this
                    .update(cx, |app, cx| {
                        if matches!(app.update_status, UpdateStatus::Downloading { .. }) {
                            app.update_status = UpdateStatus::Downloading {
                                release: rel_for_progress.clone(),
                                downloaded,
                                total,
                            };
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !updated {
                    break;
                }
            }
        })
        .detach();

        let rel_for_dl = release.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let res = updater::download_release(&rel_for_dl, |downloaded, total| {
                        let _ = prog_tx.try_send((downloaded, total));
                    });
                    drop(prog_tx);
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| match result {
                Ok(file_path) => {
                    if auto_apply_silent {
                        if app.sessions.is_empty() {
                            app.apply_downloaded_update(release, file_path, app.started_hidden, cx);
                        } else {
                            let ver = release.version.clone();
                            app.update_status = UpdateStatus::ReadyToInstall { release, file_path };
                            app.show_toast(
                                format!(
                                    "Atualização v{ver} baixada — será aplicada ao encerrar as sessões RDP."
                                ),
                                ToastKind::Info,
                                cx,
                            );
                        }
                    } else {
                        app.apply_downloaded_update(release, file_path, false, cx);
                    }
                }
                Err(err) => {
                    app.update_status = UpdateStatus::Available(release);
                    app.show_toast(
                        format!("Falha ao baixar atualização: {err}"),
                        ToastKind::Error,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn apply_downloaded_update(
        &mut self,
        release: ReleaseInfo,
        file_path: PathBuf,
        relaunch_hidden: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_status = UpdateStatus::Installing(release.clone());
        cx.notify();

        match updater::launch_updater_script(&file_path, release.is_installer, relaunch_hidden) {
            Ok(()) => {
                self.is_quitting = true;
                self.tray.take();
                self.disconnect_all_sessions(cx);
                cx.quit();
            }
            Err(err) => {
                self.update_status = UpdateStatus::ReadyToInstall { release, file_path };
                self.show_toast(
                    format!("Erro ao iniciar atualização: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
    }

    pub fn submit_export_backup(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.export_import_modal else {
            return;
        };
        if modal.is_exporting {
            return;
        }
        let pwd = modal.export_password.read(cx).value().to_string();
        let confirm = modal.export_password_confirm.read(cx).value().to_string();

        if pwd.chars().count() < 4 {
            if let Some(m) = &mut self.export_import_modal {
                m.export_error =
                    Some("A senha mestra deve ter no mínimo 4 caracteres.".to_string());
            }
            cx.notify();
            return;
        }
        if pwd != confirm {
            if let Some(m) = &mut self.export_import_modal {
                m.export_error = Some("As senhas digitadas não coincidem.".to_string());
            }
            cx.notify();
            return;
        }

        if let Some(m) = &mut self.export_import_modal {
            m.is_exporting = true;
            m.export_error = None;
        }
        cx.notify();

        let storage = self.storage.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.export_connections(&pwd) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(m) = &mut app.export_import_modal {
                    m.is_exporting = false;
                    match result {
                        Ok(data) => {
                            m.export_error = None;
                            m.exported_data = Some(data);
                        }
                        Err(err) => {
                            m.export_error = Some(format!("Erro ao gerar exportação: {err}"));
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn submit_import_backup(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.export_import_modal else {
            return;
        };
        if modal.is_importing {
            return;
        }
        let payload = modal.import_payload.read(cx).value().trim().to_string();
        let pwd = modal.import_password.read(cx).value().to_string();

        if payload.is_empty() {
            if let Some(m) = &mut self.export_import_modal {
                m.import_error = Some("Insira o arquivo ou conteúdo do backup.".to_string());
            }
            cx.notify();
            return;
        }
        if pwd.is_empty() {
            if let Some(m) = &mut self.export_import_modal {
                m.import_error = Some("Informe a senha mestra utilizada na exportação.".to_string());
            }
            cx.notify();
            return;
        }

        if let Some(m) = &mut self.export_import_modal {
            m.is_importing = true;
            m.import_error = None;
            m.import_success = None;
        }
        cx.notify();

        let storage = self.storage.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.import_connections(&payload, &pwd) })
                .await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(count) => {
                    app.reload_data(cx);
                    if let Some(m) = &mut app.export_import_modal {
                        m.is_importing = false;
                        m.import_error = None;
                        m.import_success = Some(format!(
                            "{count} perfis de conexão foram importados e salvos com sucesso!"
                        ));
                        cx.notify();
                    }
                }
                Err(err) => {
                    if let Some(m) = &mut app.export_import_modal {
                        m.is_importing = false;
                        m.import_success = None;
                        m.import_error = Some(err.to_string());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn set_theme(&mut self, preference: ThemePreference, cx: &mut Context<Self>) {
        if self.settings.theme == preference {
            return;
        }
        let mut updated = self.settings.clone();
        updated.theme = preference;
        match self.storage.save_settings(updated) {
            Ok(saved) => {
                self.settings = saved;
                theme::apply_preference(preference, cx);
                cx.notify();
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao salvar configurações: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
    }

    pub fn toggle_always_dock_connections(&mut self, cx: &mut Context<Self>) {
        let mut updated = self.settings.clone();
        updated.always_dock_connections = !updated.always_dock_connections;
        match self.storage.save_settings(updated) {
            Ok(saved) => {
                self.settings = saved;
                let message = if self.settings.always_dock_connections {
                    "Modo encaixado ativado: novas conexões abrem em aba"
                } else {
                    "Modo encaixado desativado: vale a configuração de cada perfil"
                };
                self.show_toast(message, ToastKind::Success, cx);
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao salvar configurações: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
    }

    pub fn submit_save_settings(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        let mut updated = self.settings.clone();
        updated.disable_ping_status = modal.disable_ping_status;
        updated.auto_check_ping = if modal.disable_ping_status {
            false
        } else {
            modal.auto_check_ping
        };
        updated.ping_interval_minutes = modal.ping_interval_minutes.max(1);
        updated.minimize_to_tray_on_connect = modal.minimize_to_tray_on_connect;
        updated.minimize_to_tray = modal.minimize_to_tray;
        updated.close_to_tray = if modal.minimize_to_tray {
            modal.close_to_tray
        } else {
            false
        };
        let prev_autostart = self.settings.start_with_windows;
        updated.start_with_windows = modal.start_with_windows;
        updated.confirm_before_delete = modal.confirm_before_delete;
        updated.always_dock_connections = modal.always_dock_connections;
        updated.audio_output_device = modal.audio_output_device.clone();
        updated.audio_input_device = modal.audio_input_device.clone();
        updated.auto_check_updates = modal.auto_check_updates;
        updated.auto_update_enabled = modal.auto_update_enabled;
        updated.auto_update_in_background = if modal.auto_update_enabled {
            modal.auto_update_in_background
        } else {
            false
        };
        let grp = modal.default_group.read(cx).value().trim().to_string();
        updated.default_group = if grp.is_empty() {
            "Geral".to_string()
        } else {
            grp
        };
        updated.capture_dir = modal.capture_dir.read(cx).value().trim().to_string();

        if updated.start_with_windows != prev_autostart
            && let Err(err) = autostart::set_start_with_windows(updated.start_with_windows)
        {
            self.show_toast(
                format!("Aviso ao configurar inicialização: {err}"),
                ToastKind::Error,
                cx,
            );
        }

        match self.storage.save_settings(updated) {
            Ok(saved) => {
                self.settings = saved;
                self.settings_modal = None;
                audio::apply_audio_devices(&self.settings);
                self.sync_jump_list_and_tray();
                self.restart_auto_ping_timer(cx);
                self.restart_auto_update_timer(false, cx);
                self.show_toast("Configurações salvas!", ToastKind::Success, cx);
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao salvar configurações: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
    }

    pub fn close_card_menu(&mut self) {
        self.open_card_menu_id = None;
    }

    pub fn toggle_tag(&mut self, tag: &str) {
        self.selected_tag = if self.selected_tag.as_deref() == Some(tag) {
            None
        } else {
            Some(tag.to_string())
        };
    }

    pub fn has_open_modal(&self) -> bool {
        self.connection_modal.is_some()
            || self.password_modal.is_some()
            || self.export_import_modal.is_some()
            || self.settings_modal.is_some()
            || self.is_about_open
            || self.is_update_modal_open
            || self.connection_to_delete.is_some()
    }

    fn close_top_modal(&mut self, cx: &mut Context<Self>) {
        if self.connection_to_delete.is_some() {
            self.connection_to_delete = None;
        } else if self.is_update_modal_open {
            self.is_update_modal_open = false;
        } else if self.is_about_open {
            self.is_about_open = false;
        } else if self.password_modal.is_some() {
            self.password_modal = None;
        } else if self.export_import_modal.is_some() {
            self.export_import_modal = None;
        } else if self.settings_modal.is_some() {
            self.settings_modal = None;
        } else if self.connection_modal.is_some() {
            self.connection_modal = None;
        } else if self.open_card_menu_id.is_some() {
            self.close_card_menu();
        }
        cx.notify();
    }
}

impl RdpManagerApp {
    fn render_modals(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.has_open_modal();
        if open && !self.modal_was_open {
            cx.on_next_frame(window, |this, window, cx| {
                if this.has_open_modal() && !this.modal_focus.contains_focused(window, cx) {
                    window.focus(&this.modal_focus, cx);
                }
            });
        }
        self.modal_was_open = open;
        if !open {
            return None;
        }

        Some(
            div()
                .absolute()
                .inset_0()
                .when_some(self.connection_modal.as_ref(), |el, modal| {
                    el.child(render_connection_modal(modal, cx))
                })
                .when_some(self.password_modal.as_ref(), |el, modal| {
                    el.child(render_password_modal(modal, cx))
                })
                .when_some(self.export_import_modal.as_ref(), |el, modal| {
                    el.child(render_export_import_modal(modal, cx))
                })
                .when_some(self.settings_modal.as_ref(), |el, modal| {
                    let is_checking = matches!(self.update_status, UpdateStatus::Checking);
                    el.child(render_settings_modal(modal, is_checking, cx))
                })
                .when(self.is_about_open, |el| {
                    el.child(render_about_modal(self, cx))
                })
                .when(self.is_update_modal_open, |el| {
                    el.child(render_update_modal(self, cx))
                })
                .when_some(self.connection_to_delete.as_ref(), |el, target_id| {
                    el.child(render_delete_confirm_modal(self, target_id, cx))
                })
                .focus_trap("modal-layer", &self.modal_focus)
                .into_any_element(),
        )
    }
}

impl Render for RdpManagerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let active_session_view: Option<AnyElement> = match &self.active_tab {
            ActiveTab::Session(active_id) => self
                .sessions
                .get(active_id)
                .cloned()
                .map(|session| session.update(cx, |s, cx| s.render_session_view(window, cx))),
            ActiveTab::Connections => None,
        };

        let filtered = filter_and_sort_connections(
            &self.connections,
            &self.selected_group,
            self.selected_tag.as_deref(),
            &self.search_query,
        );
        let has_filters = !self.search_query.trim().is_empty()
            || self.selected_tag.is_some()
            || self.selected_group != GROUP_ALL;

        let main_content: AnyElement = if filtered.is_empty() {
            render_empty_state(has_filters, cx)
        } else if self.view_mode == ViewMode::Grid {
            render_connection_grid(self, &filtered, window, cx)
        } else {
            render_connection_list(self, &filtered, window, cx)
        };

        div()
            .id("rdp-manager-root")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_color(p.text)
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if !matches!(this.active_tab, ActiveTab::Session(_)) {
                    this.search_input.update(cx, |s, cx| s.focus(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &NewConnection, window, cx| {
                this.select_tab(ActiveTab::Connections, window, cx);
                this.open_new_connection_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RefreshPing, _, cx| {
                this.trigger_batch_ping(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseModal, _, cx| {
                this.close_top_modal(cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, window, cx| {
                this.is_quitting = true;
                this.tray.take();
                this.disconnect_all_sessions(cx);
                window.remove_window();
                cx.quit();
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.open_card_menu_id.is_some() {
                    this.close_card_menu();
                    cx.notify();
                }
            }))
            .child(render_title_bar(self, window, cx))
            .child(match active_session_view {
                Some(session_el) => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(session_el)
                    .into_any_element(),
                None => div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(render_sidebar(self, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(render_header(self, window, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scrollbar()
                                    .px(px(CONTENT_PADDING))
                                    .pb(px(CONTENT_PADDING))
                                    .child(main_content),
                            ),
                    )
                    .into_any_element(),
            })
            .children(self.render_modals(window, cx))
            .when_some(self.toast.as_ref(), |el, toast| {
                el.child(render_toast(toast, &p))
            })
            .into_any_element()
    }
}

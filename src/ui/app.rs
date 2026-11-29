use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window, div, px, rgb,
};

use crate::models::{AppSettings, DEFAULT_RDP_PORT, PingResult, RdpConnection};
use crate::platform::single_instance::CliArgs;
use crate::platform::tray::TrayController;
use crate::platform::{AppEvent, NavigateTarget, autostart, jump_list, window_control};
use crate::services::ping;
use crate::services::rdp::RdpManager;
use crate::services::storage::StorageService;
use crate::ui::actions::{CloseModal, FocusSearch, NewConnection, QuitApp, RefreshPing};
use crate::ui::connection_grid::{
    filter_and_sort_connections, render_connection_grid, render_empty_state,
};
use crate::ui::connection_list::render_connection_list;
use crate::ui::header::render_header;
use crate::ui::modals::about_modal::render_about_modal;
use crate::ui::modals::connection_modal::{ConnectionModalState, render_connection_modal};
use crate::ui::modals::delete_confirm_modal::render_delete_confirm_modal;
use crate::ui::modals::export_import_modal::{
    ExportImportModalState, render_export_import_modal,
};
use crate::ui::modals::password_modal::{PasswordModalState, render_password_modal};
use crate::ui::modals::settings_modal::{SettingsModalState, render_settings_modal};
use crate::ui::sidebar::render_sidebar;
use crate::ui::theme;
use crate::ui::title_bar::render_title_bar;
use crate::ui::toast::{ToastKind, ToastMessage, render_toast};

pub const GROUP_ALL: &str = "ALL";
pub const GROUP_FAVORITES: &str = "FAVORITES";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
}

pub struct RdpManagerApp {
    pub storage: Arc<StorageService>,
    pub rdp: Arc<RdpManager>,
    pub tray: Option<TrayController>,
    pub is_quitting: bool,

    pub connections: Vec<RdpConnection>,
    pub settings: AppSettings,
    pub selected_group: String,
    pub selected_tag: Option<String>,
    pub search_query: String,
    pub search_input: Entity<InputState>,
    pub view_mode: ViewMode,

    pub ping_results: HashMap<String, PingResult>,
    pub is_checking_ping: bool,
    pub open_card_menu_id: Option<String>,

    // Modals
    pub connection_modal: Option<ConnectionModalState>,
    pub password_modal: Option<PasswordModalState>,
    pub export_import_modal: Option<ExportImportModalState>,
    pub settings_modal: Option<SettingsModalState>,
    pub is_about_open: bool,
    pub connection_to_delete: Option<String>,

    // Toast & Timers
    pub toast: Option<ToastMessage>,
    toast_seq: u64,
    ping_timer_gen: u64,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl RdpManagerApp {
    pub fn new(
        storage: Arc<StorageService>,
        rdp: Arc<RdpManager>,
        tray: Option<TrayController>,
        event_rx: async_channel::Receiver<AppEvent>,
        cli: CliArgs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connections = storage.get_connections();
        let settings = storage.get_settings();

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Buscar por nome, host, usuário ou grupo (Ctrl+K)...")
        });

        let sub = cx.subscribe(&search_input, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = state.read(cx).value().to_string();
                cx.notify();
            }
        });

        let focus_handle = cx.focus_handle();
        if !cli.hidden {
            window.focus(&focus_handle, cx);
        }

        let mut app = Self {
            storage,
            rdp,
            tray,
            is_quitting: false,
            connections,
            settings,
            selected_group: GROUP_ALL.to_string(),
            selected_tag: None,
            search_query: String::new(),
            search_input,
            view_mode: ViewMode::Grid,
            ping_results: HashMap::new(),
            is_checking_ping: false,
            open_card_menu_id: None,
            connection_modal: None,
            password_modal: None,
            export_import_modal: None,
            settings_modal: None,
            is_about_open: false,
            connection_to_delete: None,
            toast: None,
            toast_seq: 0,
            ping_timer_gen: 0,
            focus_handle,
            _subscriptions: vec![sub],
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

        // Ação inicial via CLI (Jump List)
        if let Some(id) = cli.connect_id {
            app.connect_by_id(&id, window, cx);
        } else if cli.new_connection {
            app.open_new_connection_modal(window, cx);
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
            AppEvent::Quit => {
                self.is_quitting = true;
                self.tray.take();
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
        self.sync_jump_list_and_tray();
        self.restart_auto_ping_timer(cx);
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
        match self.storage.get_decrypted_password(&conn.id) {
            Ok(pwd) => {
                self.password_modal = Some(PasswordModalState::new(conn, pwd));
                cx.notify();
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao descriptografar senha: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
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
        self.settings_modal = Some(SettingsModalState::from_settings(&self.settings, window, cx));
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
            self.connections.retain(|c| c.id != id);
            self.sync_jump_list_and_tray();
            self.restart_auto_ping_timer(cx);
            self.show_toast("Conexão excluída.", ToastKind::Info, cx);
        }
        self.connection_to_delete = None;
        cx.notify();
    }

    pub fn connect_by_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.connections.iter().find(|c| c.id == id).cloned() else {
            self.show_toast("Conexão não encontrada", ToastKind::Error, cx);
            return;
        };

        let decrypted = self
            .storage
            .get_decrypted_password(id)
            .unwrap_or_default();

        match self
            .rdp
            .launch_rdp(&conn, &decrypted, self.settings.default_launch_mode)
        {
            Ok(()) => {
                let _ = self.storage.update_last_connected(id);
                self.connections = self.storage.get_connections();
                self.sync_jump_list_and_tray();
                if self.settings.minimize_to_tray_on_connect {
                    self.handle_titlebar_minimize(window);
                }
                self.show_toast("Sessão RDP iniciada!", ToastKind::Success, cx);
            }
            Err(err) => {
                self.show_toast(
                    format!("Erro ao iniciar RDP: {err}"),
                    ToastKind::Error,
                    cx,
                );
            }
        }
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
            let port = c.effective_port();
            unique.insert(format!("{}:{}", c.host, port), (c.host.clone(), port));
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
                    let key = format!("{}:{}", r.host, r.port);
                    app.ping_results.insert(key, r);
                }
                app.is_checking_ping = false;
                cx.notify();
            });
        })
        .detach();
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

    pub fn submit_export_backup(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.export_import_modal else {
            return;
        };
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

        match self.storage.export_connections(&pwd) {
            Ok(data) => {
                if let Some(m) = &mut self.export_import_modal {
                    m.export_error = None;
                    m.exported_data = Some(data);
                }
                cx.notify();
            }
            Err(err) => {
                if let Some(m) = &mut self.export_import_modal {
                    m.export_error = Some(format!("Erro ao gerar exportação: {err}"));
                }
                cx.notify();
            }
        }
    }

    pub fn submit_import_backup(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.export_import_modal else {
            return;
        };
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

        match self.storage.import_connections(&payload, &pwd) {
            Ok(count) => {
                self.reload_data(cx);
                if let Some(m) = &mut self.export_import_modal {
                    m.import_error = None;
                    m.import_success = Some(format!(
                        "{count} perfis de conexão foram importados e salvos com sucesso!"
                    ));
                }
                cx.notify();
            }
            Err(err) => {
                if let Some(m) = &mut self.export_import_modal {
                    m.import_success = None;
                    m.import_error = Some(err.to_string());
                }
                cx.notify();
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
        let grp = modal.default_group.read(cx).value().trim().to_string();
        updated.default_group = if grp.is_empty() {
            "Geral".to_string()
        } else {
            grp
        };
        updated.default_launch_mode = modal.default_launch_mode;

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
                self.sync_jump_list_and_tray();
                self.restart_auto_ping_timer(cx);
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

    fn close_top_modal(&mut self, cx: &mut Context<Self>) {
        if self.connection_to_delete.is_some() {
            self.connection_to_delete = None;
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
            self.open_card_menu_id = None;
        }
        cx.notify();
    }
}

impl Render for RdpManagerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            render_connection_list(self, &filtered, cx)
        };

        div()
            .id("rdp-manager-root")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(theme::BG_SHELL))
            .text_color(rgb(theme::TEXT_SLATE_100))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search_input.update(cx, |s, cx| s.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &NewConnection, window, cx| {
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
                window.remove_window();
                cx.quit();
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.open_card_menu_id.is_some() {
                    this.open_card_menu_id = None;
                    cx.notify();
                }
            }))
            .child(render_title_bar(window, cx))
            .child(
                div()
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
                            .bg(rgb(theme::BG_MAIN))
                            .child(render_header(self, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scrollbar()
                                    .p(px(24.))
                                    .child(main_content),
                            ),
                    ),
            )
            // Modals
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
                el.child(render_settings_modal(modal, cx))
            })
            .when(self.is_about_open, |el| el.child(render_about_modal(cx)))
            .when_some(self.connection_to_delete.as_ref(), |el, target_id| {
                el.child(render_delete_confirm_modal(target_id, cx))
            })
            .when_some(self.toast.as_ref(), |el, toast| {
                el.child(render_toast(toast))
            })
    }
}

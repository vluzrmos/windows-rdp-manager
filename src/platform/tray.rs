use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::models::RdpConnection;
use crate::platform::{AppEvent, NavigateTarget};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/tray-icon.png");

#[derive(Debug, Clone)]
enum TrayAction {
    Open,
    Connections,
    Settings,
    Quit,
    Connect(String),
}

pub struct TrayController {
    tray: TrayIcon,
    actions: Arc<Mutex<HashMap<String, TrayAction>>>,
}

impl TrayController {
    pub fn new(
        tx: async_channel::Sender<AppEvent>,
        connections: &[RdpConnection],
    ) -> Result<Self> {
        let actions = Arc::new(Mutex::new(HashMap::new()));
        let menu = Self::build_menu(connections, &actions)?;
        let icon = load_tray_icon()?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(crate::platform::app_identity::APP_NAME)
            .with_icon(icon)
            .build()
            .context("Falha ao criar ícone da bandeja do sistema")?;

        let tx_click = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let _ = tx_click.send_blocking(AppEvent::ShowMainWindow);
            }
            _ => {}
        }));

        let actions_ref = Arc::clone(&actions);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = {
                let map = actions_ref.lock().unwrap();
                map.get(event.id.0.as_str()).cloned()
            };
            if let Some(action) = action {
                let app_event = match action {
                    TrayAction::Open => AppEvent::ShowMainWindow,
                    TrayAction::Connections => AppEvent::Navigate(NavigateTarget::Connections),
                    TrayAction::Settings => AppEvent::Navigate(NavigateTarget::Settings),
                    TrayAction::Quit => AppEvent::Quit,
                    TrayAction::Connect(id) => AppEvent::ConnectById(id),
                };
                let _ = tx.send_blocking(app_event);
            }
        })));

        Ok(Self { tray, actions })
    }

    pub fn update_menu(&mut self, connections: &[RdpConnection]) -> Result<()> {
        let menu = Self::build_menu(connections, &self.actions)?;
        self.tray.set_menu(Some(Box::new(menu)));
        Ok(())
    }

    fn build_menu(
        connections: &[RdpConnection],
        actions_store: &Arc<Mutex<HashMap<String, TrayAction>>>,
    ) -> Result<Menu> {
        let menu = Menu::new();
        let mut new_actions = HashMap::new();

        let open_item = MenuItem::new("Abrir Windows RDP Manager", true, None);
        new_actions.insert(open_item.id().0.clone(), TrayAction::Open);
        menu.append(&open_item)?;
        menu.append(&PredefinedMenuItem::separator())?;

        let recent_header = MenuItem::new("Recentes", false, None);
        menu.append(&recent_header)?;

        let active_connections: Vec<&RdpConnection> =
            connections.iter().filter(|c| !c.is_inactive).collect();

        let mut recents: Vec<&RdpConnection> = active_connections.clone();
        recents.sort_by(|a, b| {
            b.last_connected_at
                .unwrap_or(0)
                .cmp(&a.last_connected_at.unwrap_or(0))
        });
        recents.truncate(5);

        if recents.is_empty() {
            let empty_item = MenuItem::new("Nenhuma conexão recente", false, None);
            menu.append(&empty_item)?;
        } else {
            for conn in recents {
                let label = format_conn_title(conn);
                let item = MenuItem::new(label, true, None);
                new_actions.insert(item.id().0.clone(), TrayAction::Connect(conn.id.clone()));
                menu.append(&item)?;
            }
        }

        menu.append(&PredefinedMenuItem::separator())?;

        // Submenu Conexões
        let submenu = Submenu::new("Conexões", true);
        let open_mgr = MenuItem::new("Abrir Gerenciador de Conexões", true, None);
        new_actions.insert(open_mgr.id().0.clone(), TrayAction::Connections);
        submenu.append(&open_mgr)?;
        submenu.append(&PredefinedMenuItem::separator())?;

        if active_connections.is_empty() {
            let empty_sub = MenuItem::new("Nenhuma conexão cadastrada", false, None);
            submenu.append(&empty_sub)?;
        } else {
            let mut sorted: Vec<&RdpConnection> = active_connections;
            sorted.sort_by_key(|a| a.name.to_lowercase());
            for conn in sorted {
                let item = MenuItem::new(format_conn_title(conn), true, None);
                new_actions.insert(item.id().0.clone(), TrayAction::Connect(conn.id.clone()));
                submenu.append(&item)?;
            }
        }
        menu.append(&submenu)?;

        let settings_item = MenuItem::new("Configurações", true, None);
        new_actions.insert(settings_item.id().0.clone(), TrayAction::Settings);
        menu.append(&settings_item)?;

        menu.append(&PredefinedMenuItem::separator())?;

        let quit_item = MenuItem::new("Sair", true, None);
        new_actions.insert(quit_item.id().0.clone(), TrayAction::Quit);
        menu.append(&quit_item)?;

        *actions_store.lock().unwrap() = new_actions;
        Ok(menu)
    }
}

fn format_conn_title(conn: &RdpConnection) -> String {
    if conn.name.trim().is_empty() {
        conn.host.clone()
    } else {
        format!("{} ({})", conn.name, conn.host)
    }
}

fn load_tray_icon() -> Result<Icon> {
    let img = image::load_from_memory(TRAY_ICON_PNG)
        .context("Falha ao decodificar tray-icon.png")?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height)
        .context("Falha ao criar Icon da bandeja")
}

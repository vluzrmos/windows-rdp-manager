pub mod app_identity;
pub mod autostart;
pub mod file_dialog;
pub mod jump_list;
pub mod keyboard_hook;
pub mod remote_cursor;
pub mod single_instance;
pub mod system_theme;
pub mod tray;
pub mod window_control;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigateTarget {
    Settings,
    Connections,
    NewConnection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    ShowMainWindow,
    ConnectById(String),
    Navigate(NavigateTarget),
    UndockSession(String),
    RedockSession(String),
    ToggleSessionFullscreen(String),
    CloseSession(String),
    Quit,
}

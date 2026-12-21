//! Identidade do aplicativo no Windows.
//!
//! Compilações de desenvolvimento (`cargo run`, `cargo test`) usam identidade própria para nunca
//! ler ou alterar as conexões, a instância em execução, a Jump List ou a inicialização automática
//! do aplicativo instalado.

use windows::core::{PCWSTR, w};

#[cfg(not(debug_assertions))]
mod names {
    use super::*;
    pub const APP_NAME: &str = "Windows RDP Manager";
    pub const APP_USER_MODEL_ID: &str = "br.com.vluzrmos.windowsrdpmanager";
    pub const DATA_DIR_NAME: &str = "windows-rdp-manager";
    pub const UPDATE_TEMP_DIR_NAME: &str = "windows-rdp-manager-update";
    pub const MUTEX_NAME: PCWSTR = w!(r"Local\br.com.vluzrmos.windowsrdpmanager.single_instance");
    pub const PIPE_NAME: PCWSTR = w!(r"\\.\pipe\br.com.vluzrmos.windowsrdpmanager.ipc");
    pub const AUTOSTART_VALUE_NAME: PCWSTR = w!("Windows RDP Manager");
}

#[cfg(debug_assertions)]
mod names {
    use super::*;
    pub const APP_NAME: &str = "Windows RDP Manager (dev)";
    pub const APP_USER_MODEL_ID: &str = "br.com.vluzrmos.windowsrdpmanager.dev";
    pub const DATA_DIR_NAME: &str = "windows-rdp-manager-dev";
    pub const UPDATE_TEMP_DIR_NAME: &str = "windows-rdp-manager-dev-update";
    pub const MUTEX_NAME: PCWSTR =
        w!(r"Local\br.com.vluzrmos.windowsrdpmanager.dev.single_instance");
    pub const PIPE_NAME: PCWSTR = w!(r"\\.\pipe\br.com.vluzrmos.windowsrdpmanager.dev.ipc");
    pub const AUTOSTART_VALUE_NAME: PCWSTR = w!("Windows RDP Manager (dev)");
}

pub use names::*;

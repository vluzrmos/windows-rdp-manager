use anyhow::{Context, Result};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    RegCloseKey,
};
use windows::core::w;

use crate::platform::app_identity::AUTOSTART_VALUE_NAME;

const RUN_SUBKEY: windows::core::PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const LEGACY_VALUE_NAME: windows::core::PCWSTR = w!("electron.app.Windows RDP Manager");

/// Configura ou remove a inicialização automática com o Windows (`--hidden`).
pub fn set_start_with_windows(enabled: bool) -> Result<()> {
    let mut hkey = HKEY::default();
    unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_SET_VALUE, &mut hkey)
            .ok()
            .context("Falha ao abrir chave Run do registro")?;
    }
    if !cfg!(debug_assertions) {
        let _ = unsafe { RegDeleteValueW(hkey, LEGACY_VALUE_NAME) };
    }

    let result = if enabled {
        let exe = std::env::current_exe().context("Não foi possível localizar executável atual")?;
        let command = format!("\"{}\" --hidden", exe.display());
        let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        unsafe {
            RegSetValueExW(hkey, AUTOSTART_VALUE_NAME, Some(0), REG_SZ, Some(bytes))
                .ok()
                .context("Falha ao gravar inicialização no registro")
        }
    } else {
        let status = unsafe { RegDeleteValueW(hkey, AUTOSTART_VALUE_NAME) };
        if status.is_ok() || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            status
                .ok()
                .context("Falha ao remover inicialização do registro")
        }
    };

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}

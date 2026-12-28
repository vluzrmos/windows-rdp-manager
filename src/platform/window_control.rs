use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SetCurrentProcessExplicitAppUserModelID,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
    SW_HIDE, SW_MAXIMIZE, SW_NORMAL, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow,
    ShowWindow, ShowWindowAsync,
};
use windows::core::{PCWSTR, w};

use crate::platform::app_identity::APP_USER_MODEL_ID;

pub const REPOSITORY_URL: &str = "https://github.com/vluzrmos/windows-rdp-manager";

pub fn set_app_user_model_id() {
    let app_id = windows::core::HSTRING::from(APP_USER_MODEL_ID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&app_id);
    }
}

/// Pede ao Explorer que releia os ícones. O cache dele é por caminho do arquivo, então um
/// executável atualizado no mesmo lugar continuaria com o ícone anterior.
pub fn refresh_shell_icons() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

/// Tom da borda e do Mica da janela, que o Windows escolhe separado do conteúdo.
pub fn set_dark_frame(window: &Window, dark: bool) {
    let Some(hwnd) = hwnd_from_window(window) else {
        return;
    };
    let enabled = windows::core::BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as *mut core::ffi::c_void),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &raw const enabled as *const _,
            size_of_val(&enabled) as u32,
        );
    }
}

pub fn hide_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
    }
}

pub fn show_and_focus_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        let fg = GetForegroundWindow();
        let fg_thread = if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_thread = GetCurrentThreadId();
        let attached = if fg_thread != 0 && fg_thread != cur_thread {
            AttachThreadInput(cur_thread, fg_thread, true).as_bool()
        } else {
            false
        };

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(cur_thread, fg_thread, false);
        }
    }
}

/// A janela está na tela: nem oculta na bandeja, nem minimizada.
pub fn is_window_presented(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

pub fn is_window_maximized(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe { IsZoomed(hwnd).as_bool() }
}

/// Alterna corretamente entre maximizado e restaurado no Windows de forma assíncrona.
/// IMPORTANTE: deve usar `ShowWindowAsync` (nunca `ShowWindow` síncrono), pois o
/// `ShowWindow` síncrono dispara `WM_SIZE` dentro do `on_click` do GPUI enquanto o
/// estado da janela ainda está emprestado, fazendo o GPUI descartar o resize do viewport.
pub fn toggle_maximize(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let cmd = if IsZoomed(hwnd).as_bool() {
            SW_NORMAL
        } else {
            SW_MAXIMIZE
        };
        let _ = ShowWindowAsync(hwnd, cmd);
    }
}

/// Retorna a resolução física `(largura, altura)` do monitor onde a janela está posicionada.
pub fn current_monitor_size(hwnd_raw: isize) -> Option<(u16, u16)> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let w = (info.rcMonitor.right - info.rcMonitor.left).clamp(200, 8192) as u16;
        let h = (info.rcMonitor.bottom - info.rcMonitor.top).clamp(200, 8192) as u16;
        Some((w - (w % 2), h - (h % 2)))
    }
}

/// Abre a tela "Proteção contra ransomware" (Acesso Controlado a Pastas) da
/// Segurança do Windows, onde o usuário pode permitir o app.
pub fn open_defender_ransomware_protection() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("windowsdefender://ransomwareprotection"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// Abre apenas URLs pertencentes ao repositório oficial do projeto no navegador padrão.
pub fn open_external_url(url: &str) {
    let allowed = url == REPOSITORY_URL
        || url.starts_with("https://github.com/vluzrmos/windows-rdp-manager/");
    if !allowed {
        return;
    }

    let wide_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide_url.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

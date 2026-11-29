use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetWindowThreadProcessId, IsWindow, PostMessageW,
};

/// Mensagem (WM_APP + 0x52) tratada pelo `SessionForm` do `RdpHost.exe` para restaurar a sessão.
pub const WM_RESTORE_SESSION: u32 = 0x8000 + 0x52;

/// Pede à janela de uma sessão RDP embutida já aberta que se restaure e venha para frente.
pub fn bring_to_front(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }

    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }

        let mut process_id: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut process_id));
        if process_id != 0 {
            let _ = AllowSetForegroundWindow(process_id);
        }

        PostMessageW(Some(hwnd), WM_RESTORE_SESSION, WPARAM(0), LPARAM(0)).is_ok()
    }
}

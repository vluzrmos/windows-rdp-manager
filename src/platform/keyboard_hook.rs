use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP, MSG, SetWindowsHookExW, TranslateMessage,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::platform::AppEvent;
use crate::services::ironrdp_session::IronRdpHandle;

#[derive(Clone)]
struct ActiveKeyboardCapture {
    session_id: String,
    hwnd: isize,
    handle: IronRdpHandle,
    app_tx: async_channel::Sender<AppEvent>,
}

static ACTIVE_CAPTURE: Mutex<Option<ActiveKeyboardCapture>> = Mutex::new(None);
static HOOK_STARTED: OnceLock<()> = OnceLock::new();
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
static ALT_DOWN: AtomicBool = AtomicBool::new(false);
static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);

fn ensure_hook_installed() {
    HOOK_STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("rdp-ll-keyboard-hook".to_string())
            .spawn(|| unsafe {
                let hook: HHOOK = match SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(low_level_keyboard_proc),
                    None,
                    0,
                ) {
                    Ok(h) => h,
                    Err(_) => return,
                };
                let _keep_alive = hook;
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            });
    });
}

/// Captures low-level keyboard events (`Alt+Tab`, `Win`, `Ctrl+Alt+...`, etc.) while
/// `hwnd` is the foreground window and forwards raw scancodes directly into `handle`.
pub fn set_active_capture(
    session_id: String,
    hwnd: isize,
    handle: IronRdpHandle,
    app_tx: async_channel::Sender<AppEvent>,
) {
    if hwnd == 0 {
        return;
    }
    ensure_hook_installed();
    if let Ok(mut guard) = ACTIVE_CAPTURE.lock() {
        let same_target = guard
            .as_ref()
            .is_some_and(|c| c.session_id == session_id && c.hwnd == hwnd);
        if !same_target {
            reset_modifier_tracking();
        }
        *guard = Some(ActiveKeyboardCapture {
            session_id,
            hwnd,
            handle,
            app_tx,
        });
    }
}

pub fn clear_capture_for_session(session_id: &str) {
    if let Ok(mut guard) = ACTIVE_CAPTURE.lock()
        && guard.as_ref().is_some_and(|c| c.session_id == session_id)
        && let Some(cap) = guard.take()
    {
        release_all_modifiers(&cap.handle);
    }
}

pub fn clear_all_capture() {
    if let Ok(mut guard) = ACTIVE_CAPTURE.lock()
        && let Some(cap) = guard.take()
    {
        release_all_modifiers(&cap.handle);
    }
}

pub fn is_capturing_session(session_id: &str) -> bool {
    ACTIVE_CAPTURE
        .try_lock()
        .ok()
        .and_then(|g| g.as_ref().map(|c| c.session_id == session_id))
        .unwrap_or(false)
}

fn reset_modifier_tracking() {
    CTRL_DOWN.store(false, Ordering::Relaxed);
    ALT_DOWN.store(false, Ordering::Relaxed);
    SHIFT_DOWN.store(false, Ordering::Relaxed);
    WIN_DOWN.store(false, Ordering::Relaxed);
}

fn release_all_modifiers(handle: &IronRdpHandle) {
    if CTRL_DOWN.swap(false, Ordering::Relaxed) {
        handle.send_key_scancode(0x1D, false, false);
        handle.send_key_scancode(0x1D, true, false);
    }
    if ALT_DOWN.swap(false, Ordering::Relaxed) {
        handle.send_key_scancode(0x38, false, false);
        handle.send_key_scancode(0x38, true, false);
    }
    if SHIFT_DOWN.swap(false, Ordering::Relaxed) {
        handle.send_key_scancode(0x2A, false, false);
        handle.send_key_scancode(0x36, false, false);
    }
    if WIN_DOWN.swap(false, Ordering::Relaxed) {
        handle.send_key_scancode(0x5B, true, false);
        handle.send_key_scancode(0x5C, true, false);
    }
}

/// Normalizes a Windows `KBDLLHOOKSTRUCT` key event into `(ps2_set1_scancode, extended)`.
pub fn translate_ll_key(vk_code: u32, scan_code: u32, flags: u32) -> Option<(u8, bool)> {
    let raw_extended = (flags & LLKHF_EXTENDED.0) != 0;
    let normalized = match vk_code {
        0xA0 => (0x2A, false), // VK_LSHIFT
        0xA1 => (0x36, false), // VK_RSHIFT (Windows LL-hook quirks often misreport extended)
        0xA2 => (0x1D, false), // VK_LCONTROL
        0xA3 => (0x1D, true),  // VK_RCONTROL
        0xA4 => (0x38, false), // VK_LMENU (Left Alt)
        0xA5 => (0x38, true),  // VK_RMENU (AltGr)
        0x5B => (0x5B, true),  // VK_LWIN
        0x5C => (0x5C, true),  // VK_RWIN
        0x5D => (0x5D, true),  // VK_APPS
        0x2C => (0x37, true),  // VK_SNAPSHOT (PrintScreen)
        0x90 => (0x45, false), // VK_NUMLOCK
        _ => {
            let sc = (scan_code & 0xFF) as u8;
            if sc == 0 {
                return None;
            }
            (sc, raw_extended)
        }
    };
    Some(normalized)
}

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code < 0 {
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }

    let kb = unsafe { &*(l_param.0 as *const KBDLLHOOKSTRUCT) };
    if (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }

    let cap = match ACTIVE_CAPTURE.try_lock() {
        Ok(guard) => match guard.as_ref() {
            Some(c) => c.clone(),
            None => return unsafe { CallNextHookEx(None, n_code, w_param, l_param) },
        },
        Err(_) => return unsafe { CallNextHookEx(None, n_code, w_param, l_param) },
    };

    let fg = unsafe { GetForegroundWindow() };
    if fg != HWND(cap.hwnd as *mut core::ffi::c_void) {
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }

    let pressed = (kb.flags.0 & LLKHF_UP.0) == 0
        && (w_param.0 as u32 == WM_KEYDOWN || w_param.0 as u32 == WM_SYSKEYDOWN);

    match kb.vkCode {
        0xA2 | 0xA3 | 0x11 => CTRL_DOWN.store(pressed, Ordering::Relaxed),
        0xA4 | 0xA5 | 0x12 => ALT_DOWN.store(pressed, Ordering::Relaxed),
        0xA0 | 0xA1 | 0x10 => SHIFT_DOWN.store(pressed, Ordering::Relaxed),
        0x5B | 0x5C => WIN_DOWN.store(pressed, Ordering::Relaxed),
        _ => {}
    }

    let ctrl_held = CTRL_DOWN.load(Ordering::Relaxed);
    let alt_held = ALT_DOWN.load(Ordering::Relaxed);

    // Let Windows handle Secure Attention Sequence (Ctrl+Alt+Del).
    if ctrl_held && alt_held && kb.vkCode == 0x2E {
        release_all_modifiers(&cap.handle);
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }

    // Toggle fullscreen cleanly on Ctrl+Alt+Break / Ctrl+Alt+Pause.
    if ctrl_held && alt_held && matches!(kb.vkCode, 0x03 | 0x13) {
        if pressed {
            release_all_modifiers(&cap.handle);
            let _ = cap
                .app_tx
                .try_send(AppEvent::ToggleSessionFullscreen(cap.session_id.clone()));
        }
        return LRESULT(1);
    }

    if let Some((sc, ext)) = translate_ll_key(kb.vkCode, kb.scanCode, kb.flags.0) {
        cap.handle.send_key_scancode(sc, ext, pressed);
    }

    LRESULT(1)
}

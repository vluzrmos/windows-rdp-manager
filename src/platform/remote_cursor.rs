use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HGDIOBJ,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HCURSOR, HICON, HTCLIENT, ICONINFO, IDC_ARROW, LoadCursorW,
    SetCursor, WM_NCDESTROY, WM_SETCURSOR, WM_USER,
};
use windows::core::BOOL;

use crate::services::ironrdp_session::RemotePointerUpdate;

const CURSOR_SUBCLASS_ID: usize = 0x5244_5043;

struct OwnedCursor(HCURSOR);

impl Drop for OwnedCursor {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DestroyIcon(HICON(self.0.0));
            }
        }
    }
}

enum ActiveRemoteCursor {
    Default,
    Hidden,
    Custom(OwnedCursor),
}

struct WindowCursorEntry {
    session_id: String,
    active_hover: bool,
    cursor: ActiveRemoteCursor,
}

thread_local! {
    static WINDOW_CURSORS: RefCell<HashMap<isize, WindowCursorEntry>> = RefCell::new(HashMap::new());
    static SUBCLASSED_HWNDS: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
}

/// Converts an IronRDP RGBA pointer bitmap into a native Win32 `HCURSOR`.
fn create_cursor_from_rgba(
    width: u16,
    height: u16,
    hotspot_x: u16,
    hotspot_y: u16,
    rgba: &[u8],
) -> Option<OwnedCursor> {
    let w = usize::from(width);
    let h = usize::from(height);
    let pixel_count = w.checked_mul(h)?;
    let byte_len = pixel_count.checked_mul(4)?;
    if w == 0 || h == 0 || rgba.len() < byte_len {
        return None;
    }

    let hs_x = u32::from(hotspot_x.min(width - 1));
    let hs_y = u32::from(hotspot_y.min(height - 1));

    let header = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: w as i32,
        // Negative height creates a top-down DIB matching RGBA row order.
        bV5Height: -(h as i32),
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };

    unsafe {
        let mut bits: *mut c_void = core::ptr::null_mut();
        let color_bmp = CreateDIBSection(
            None,
            (&header as *const BITMAPV5HEADER).cast::<BITMAPINFO>(),
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )
        .ok()?;

        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            return None;
        }

        let dst = core::slice::from_raw_parts_mut(bits.cast::<u8>(), byte_len);
        for (src_px, dst_px) in rgba[..byte_len]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            dst_px[0] = src_px[2]; // B
            dst_px[1] = src_px[1]; // G
            dst_px[2] = src_px[0]; // R
            dst_px[3] = src_px[3]; // A
        }

        let mask_bmp = CreateBitmap(w as i32, h as i32, 1, 1, None);
        if mask_bmp.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            return None;
        }

        let icon_info = ICONINFO {
            fIcon: BOOL(0),
            xHotspot: hs_x,
            yHotspot: hs_y,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&icon_info).ok();
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));

        icon.map(|hicon| OwnedCursor(HCURSOR(hicon.0)))
    }
}

fn build_active_cursor(update: &RemotePointerUpdate) -> ActiveRemoteCursor {
    match update {
        RemotePointerUpdate::Default => ActiveRemoteCursor::Default,
        RemotePointerUpdate::Hidden => ActiveRemoteCursor::Hidden,
        RemotePointerUpdate::Bitmap {
            width,
            height,
            hotspot_x,
            hotspot_y,
            rgba,
        } => match create_cursor_from_rgba(*width, *height, *hotspot_x, *hotspot_y, rgba) {
            Some(owned) => ActiveRemoteCursor::Custom(owned),
            None => ActiveRemoteCursor::Default,
        },
    }
}

fn apply_default_arrow_cursor() {
    unsafe {
        if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(arrow));
        }
    }
}

fn apply_cursor(cursor: &ActiveRemoteCursor) {
    unsafe {
        match cursor {
            ActiveRemoteCursor::Custom(owned) => {
                SetCursor(Some(owned.0));
            }
            ActiveRemoteCursor::Hidden => {
                SetCursor(None);
            }
            ActiveRemoteCursor::Default => {
                apply_default_arrow_cursor();
            }
        }
    }
}

unsafe extern "system" fn cursor_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    _ref_data: usize,
) -> LRESULT {
    let hwnd_raw = hwnd.0 as isize;
    if msg == WM_NCDESTROY {
        WINDOW_CURSORS.with(|map| {
            map.borrow_mut().remove(&hwnd_raw);
        });
        SUBCLASSED_HWNDS.with(|set| {
            set.borrow_mut().remove(&hwnd_raw);
        });
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(cursor_subclass_proc), CURSOR_SUBCLASS_ID);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
    }

    if msg == WM_SETCURSOR && (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
        let handled = WINDOW_CURSORS.with(|map| {
            let map_ref = map.borrow();
            let Some(entry) = map_ref.get(&hwnd_raw) else {
                return false;
            };
            if !entry.active_hover {
                return false;
            }
            match &entry.cursor {
                ActiveRemoteCursor::Custom(owned) => {
                    unsafe {
                        SetCursor(Some(owned.0));
                    }
                    true
                }
                ActiveRemoteCursor::Hidden => {
                    unsafe {
                        SetCursor(None);
                    }
                    true
                }
                ActiveRemoteCursor::Default => false,
            }
        });
        if handled {
            return LRESULT(1);
        }
    }

    let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };

    // GPUI posts WM_GPUI_CURSOR_STYLE_CHANGED (WM_USER + 1) asynchronously when cursor styles
    // transition (e.g. leaving the pill/toolbar back into the RDP canvas). Re-apply the remote
    // cursor immediately afterwards so GPUI doesn't clobber an active remote pointer bitmap.
    if msg == WM_USER + 1 {
        WINDOW_CURSORS.with(|map| {
            if let Some(entry) = map.borrow().get(&hwnd_raw)
                && entry.active_hover
                && !matches!(entry.cursor, ActiveRemoteCursor::Default)
            {
                apply_cursor(&entry.cursor);
            }
        });
    }

    result
}

fn ensure_subclassed(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let already = SUBCLASSED_HWNDS.with(|set| set.borrow().contains(&hwnd_raw));
    if already {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let ok = unsafe { SetWindowSubclass(hwnd, Some(cursor_subclass_proc), CURSOR_SUBCLASS_ID, 0) };
    if ok.as_bool() {
        SUBCLASSED_HWNDS.with(|set| {
            set.borrow_mut().insert(hwnd_raw);
        });
    }
}

/// Updates the remote cursor associated with a window/session and applies it immediately
/// when the pointer is hovering over the RDP viewport.
pub fn sync_cursor(
    hwnd_raw: isize,
    session_id: &str,
    update: Option<&RemotePointerUpdate>,
    active_hover: bool,
) {
    if hwnd_raw == 0 {
        return;
    }

    if !active_hover {
        let owned_by_other = WINDOW_CURSORS.with(|map| {
            map.borrow()
                .get(&hwnd_raw)
                .is_some_and(|entry| entry.session_id != session_id)
        });
        if owned_by_other {
            return;
        }
    }

    ensure_subclassed(hwnd_raw);

    let (should_apply_active, should_restore_arrow) = WINDOW_CURSORS.with(|map| {
        let mut map_mut = map.borrow_mut();
        if let Some(entry) = map_mut.get_mut(&hwnd_raw) {
            let was_active = entry.active_hover;
            if entry.session_id != session_id {
                entry.session_id.clear();
                entry.session_id.push_str(session_id);
            }
            if let Some(ptr_update) = update {
                entry.cursor = build_active_cursor(ptr_update);
            }
            entry.active_hover = active_hover;
            if active_hover {
                apply_cursor(&entry.cursor);
                (true, false)
            } else {
                (false, was_active)
            }
        } else {
            let cursor = update
                .map(build_active_cursor)
                .unwrap_or(ActiveRemoteCursor::Default);
            if active_hover {
                apply_cursor(&cursor);
            }
            map_mut.insert(
                hwnd_raw,
                WindowCursorEntry {
                    session_id: session_id.to_string(),
                    active_hover,
                    cursor,
                },
            );
            (active_hover, false)
        }
    });

    if !should_apply_active && should_restore_arrow {
        apply_default_arrow_cursor();
    }
}

/// Clears any stored remote cursor state for a session and restores the standard cursor
/// if that session currently owned the active viewport cursor.
pub fn clear_for_session(session_id: &str) {
    let mut restored = false;
    WINDOW_CURSORS.with(|map| {
        let mut map_mut = map.borrow_mut();
        map_mut.retain(|_, entry| {
            if entry.session_id == session_id {
                if entry.active_hover {
                    restored = true;
                }
                false
            } else {
                true
            }
        });
    });
    if restored {
        apply_default_arrow_cursor();
    }
}

//! Aparência escolhida nas Configurações do Windows: tema, cor de destaque e suporte a Mica.

use std::sync::Mutex;

use windows::UI::Color;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

/// Primeira versão com `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
const MICA_MIN_BUILD: u32 = 22621;

const DEFAULT_ACCENT_DARK: u32 = 0x4cc2ff;
const DEFAULT_ACCENT_LIGHT: u32 = 0x0067c0;

/// Em leituras simultâneas, o Windows às vezes devolve preto sem indicar erro.
static COLOR_READ: Mutex<()> = Mutex::new(());

fn system_color(kind: UIColorType) -> Option<Color> {
    let _guard = COLOR_READ.lock().unwrap_or_else(|e| e.into_inner());
    UISettings::new().and_then(|s| s.GetColorValue(kind)).ok()
}

/// Mesmo critério do GPUI, para o app e a moldura da janela nunca divergirem.
pub fn is_dark() -> bool {
    system_color(UIColorType::Foreground)
        .is_none_or(|c| 5 * u32::from(c.G) + 2 * u32::from(c.R) + u32::from(c.B) > 8 * 128)
}

/// Tom da cor de destaque (`0xRRGGBB`) que o próprio Windows usa nos controles de cada tema.
pub fn accent(dark: bool) -> u32 {
    let (shade, fallback) = if dark {
        (UIColorType::AccentLight2, DEFAULT_ACCENT_DARK)
    } else {
        (UIColorType::AccentDark1, DEFAULT_ACCENT_LIGHT)
    };
    system_color(shade).map_or(fallback, |c| {
        (u32::from(c.R) << 16) | (u32::from(c.G) << 8) | u32::from(c.B)
    })
}

pub fn supports_mica() -> bool {
    let mut version = OSVERSIONINFOW::default();
    unsafe { RtlGetVersion(&mut version) }.is_ok() && version.dwBuildNumber >= MICA_MIN_BUILD
}

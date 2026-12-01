use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Rgba, rgb};

pub const BG_SHELL: u32 = 0x0b0f19;
pub const BG_SIDEBAR: u32 = 0x0d1322;
pub const BG_MAIN: u32 = 0x0e1424;
pub const BG_TITLEBAR: u32 = 0x0f172a;
pub const BG_MODAL: u32 = 0x111827;
pub const BG_CARD: u32 = 0x131b2e;
pub const BG_CARD_HOVER: u32 = 0x18223a;
pub const BG_CARD_INACTIVE: u32 = 0x1c1a22;
pub const BG_CARD_INACTIVE_HOVER: u32 = 0x222029;
pub const BORDER_INACTIVE: u32 = 0x3b3645;
pub const INACTIVE_PILL_BG: u32 = 0x2c2836;
pub const INACTIVE_PILL_BORDER: u32 = 0x4b4559;
pub const INACTIVE_TEXT: u32 = 0xa8a2b3;
pub const INACTIVE_DOT: u32 = 0x857d94;
pub const BG_SLATE_900: u32 = 0x0f172a;
pub const BG_SLATE_950: u32 = 0x020617;
pub const BG_SLATE_800: u32 = 0x1e293b;
pub const BG_SLATE_700: u32 = 0x334155;

pub const BORDER_SLATE_800: u32 = 0x1e293b;
pub const BORDER_SLATE_700: u32 = 0x334155;

pub const TEXT_WHITE: u32 = 0xffffff;
pub const TEXT_SLATE_100: u32 = 0xf1f5f9;
pub const TEXT_SLATE_200: u32 = 0xe2e8f0;
pub const TEXT_SLATE_300: u32 = 0xcbd5e1;
pub const TEXT_SLATE_400: u32 = 0x94a3b8;
pub const TEXT_SLATE_500: u32 = 0x64748b;
pub const TEXT_SLATE_600: u32 = 0x475569;

pub const BLUE_600: u32 = 0x2563eb;
pub const BLUE_500: u32 = 0x3b82f6;
pub const BLUE_400: u32 = 0x60a5fa;
pub const BLUE_300: u32 = 0x93c5fd;
pub const BLUE_950: u32 = 0x172554;
pub const BLUE_900: u32 = 0x1e3a8a;

pub const EMERALD_400: u32 = 0x34d399;
pub const EMERALD_950: u32 = 0x022c22;
pub const EMERALD_800: u32 = 0x065f46;

pub const ROSE_600: u32 = 0xe11d48;
pub const ROSE_500: u32 = 0xf43f5e;
pub const ROSE_400: u32 = 0xfb7185;
pub const ROSE_300: u32 = 0xfda4af;
pub const ROSE_950: u32 = 0x4c0519;
pub const ROSE_800: u32 = 0x9f1239;

pub const AMBER_600: u32 = 0xd97706;
pub const AMBER_400: u32 = 0xfbbf24;
pub const AMBER_300: u32 = 0xfcd34d;
pub const AMBER_950: u32 = 0x451a03;
pub const AMBER_800: u32 = 0x92400e;

pub const CYAN_400: u32 = 0x22d3ee;
pub const RED_600: u32 = 0xdc2626;

pub fn color_alpha(hex: u32, alpha: f32) -> Hsla {
    let c: Rgba = rgb(hex);
    Hsla::from(Rgba { a: alpha, ..c })
}

pub fn apply_dark_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = rgb(BG_MAIN).into();
        theme.colors.foreground = rgb(TEXT_SLATE_100).into();
        theme.colors.border = rgb(BORDER_SLATE_700).into();
        theme.colors.input = rgb(TEXT_SLATE_500).into();
        theme.colors.primary = rgb(BLUE_600).into();
        theme.colors.primary_hover = rgb(BLUE_500).into();
        theme.colors.primary_foreground = rgb(TEXT_WHITE).into();
        theme.colors.secondary = rgb(BG_SLATE_800).into();
        theme.colors.secondary_hover = rgb(BG_SLATE_700).into();
        theme.colors.secondary_foreground = rgb(TEXT_SLATE_200).into();
        theme.colors.accent = rgb(BG_SLATE_800).into();
        theme.colors.accent_foreground = rgb(TEXT_WHITE).into();
        theme.colors.popover = rgb(BG_SLATE_900).into();
        theme.colors.popover_foreground = rgb(TEXT_SLATE_200).into();
        theme.colors.muted = rgb(BG_SLATE_900).into();
        theme.colors.muted_foreground = rgb(TEXT_SLATE_400).into();
        theme.colors.ring = rgb(BLUE_500).into();
        theme.colors.caret = rgb(BLUE_400).into();
        theme.colors.selection = color_alpha(BLUE_600, 0.35);
        theme.colors.danger = rgb(ROSE_600).into();
        theme.colors.danger_hover = rgb(ROSE_500).into();
        theme.colors.danger_foreground = rgb(TEXT_WHITE).into();
    });
}

//! Tema Fluent, no visual das Configurações do Windows 11. As cores são as mesmas do YASCT
//! (`src/fluent.rs`), para os dois aplicativos terem a mesma identidade.

use std::sync::OnceLock;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Rgba, WindowBackgroundAppearance, px, rgb};

use crate::models::ThemePreference;
use crate::platform::{system_theme, window_control};

/// Fundo do botão de fechar e de ações destrutivas, nos dois temas.
pub const DANGER_FILL: u32 = 0xc42b1c;

pub fn color_alpha(hex: u32, alpha: f32) -> Hsla {
    let c: Rgba = rgb(hex);
    Hsla::from(Rgba { a: alpha, ..c })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Fundo translúcido do Windows 11; sem ele, `background` é pintado.
    pub mica: bool,
    pub background: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// Texto do que está desativado, ainda legível.
    pub disabled: Hsla,
    pub card: Hsla,
    /// Fundo opaco de menus, avisos e diálogos.
    pub flyout: Hsla,
    pub stroke: Hsla,
    pub control: Hsla,
    pub control_hover: Hsla,
    pub control_pressed: Hsla,
    pub key: Hsla,
    pub key_edge: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub star: Hsla,
}

impl Palette {
    pub fn new(dark: bool, accent: u32, mica: bool) -> Self {
        let solid = |hex: u32| color_alpha(hex, 1.0);
        let accent_color = solid(accent);
        let on_accent = solid(readable_over(accent));
        if dark {
            Self {
                dark,
                mica,
                background: solid(0x202020),
                text: solid(0xffffff),
                muted: color_alpha(0xffffff, 0.70),
                disabled: color_alpha(0xffffff, 0.54),
                card: solid(0x2d2d2d),
                flyout: solid(0x272727),
                stroke: color_alpha(0xffffff, 0.09),
                control: color_alpha(0xffffff, 0.07),
                control_hover: color_alpha(0xffffff, 0.11),
                control_pressed: color_alpha(0xffffff, 0.04),
                key: solid(0x3b3b3b),
                key_edge: solid(0x555555),
                accent: accent_color,
                on_accent,
                success: solid(0x6ccb5f),
                warning: solid(0xfce100),
                danger: solid(0xff99a4),
                star: solid(0xfce100),
            }
        } else {
            Self {
                dark,
                mica,
                background: solid(0xf3f3f3),
                text: color_alpha(0x000000, 0.90),
                muted: color_alpha(0x000000, 0.61),
                disabled: color_alpha(0x000000, 0.56),
                card: solid(0xfbfbfb),
                flyout: solid(0xf9f9f9),
                stroke: color_alpha(0x000000, 0.10),
                control: color_alpha(0xffffff, 0.80),
                control_hover: color_alpha(0x000000, 0.04),
                control_pressed: color_alpha(0x000000, 0.08),
                key: solid(0xffffff),
                key_edge: solid(0xc8c8c8),
                accent: accent_color,
                on_accent,
                success: solid(0x0f7b0f),
                warning: solid(0x9d5d00),
                danger: solid(DANGER_FILL),
                star: solid(0xc28100),
            }
        }
    }

    pub fn dialog(&self) -> Hsla {
        if self.dark {
            self.flyout
        } else {
            self.background
        }
    }

    /// A cor de destaque é sempre a selecionada agora nas Configurações do Windows.
    pub fn from_preference(preference: ThemePreference) -> Self {
        let dark = match preference {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => system_theme::is_dark(),
        };
        Self::new(
            dark,
            system_theme::accent(dark),
            system_theme::supports_mica(),
        )
    }
}

/// Preto ou branco, o que tiver mais contraste (WCAG) sobre `background`.
fn readable_over(background: u32) -> u32 {
    let linear = |shift: u32| {
        let v = ((background >> shift) & 0xff) as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0);
    // Nesta luminância os dois contrastes são iguais.
    if luminance > 0.179 {
        0x000000
    } else {
        0xffffff
    }
}

struct ActiveTheme {
    palette: Palette,
    /// `None` em um tema fixo, que não acompanha nada do Windows.
    preference: Option<ThemePreference>,
}

impl Global for ActiveTheme {}

pub fn palette(cx: &App) -> Palette {
    cx.try_global::<ActiveTheme>().map_or_else(
        || Palette::new(true, 0x4cc2ff, false),
        |theme| theme.palette,
    )
}

/// Aplica o tema escolhido; [`sync_with_system`] o mantém atualizado.
pub fn apply_preference(preference: ThemePreference, cx: &mut App) {
    apply(Palette::from_preference(preference), Some(preference), cx);
    cx.refresh_windows();
    sync_window_frames(cx);
}

/// Aplica um tema fixo, que não acompanha o Windows.
pub fn apply_fixed_theme(palette: Palette, cx: &mut App) {
    apply(palette, None, cx);
}

/// Acompanha uma troca de tema ou de cor de destaque feita com o app aberto.
pub fn sync_with_system(cx: &mut App) {
    let Some(preference) = cx
        .try_global::<ActiveTheme>()
        .and_then(|theme| theme.preference)
    else {
        return;
    };
    let current = Palette::from_preference(preference);
    if current != palette(cx) {
        apply(current, Some(preference), cx);
        cx.refresh_windows();
    }
    sync_window_frames(cx);
}

/// O GPUI volta a moldura para o tema do Windows logo depois de avisar que ele mudou, por isso
/// o ajuste fica para depois do evento atual.
fn sync_window_frames(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            let dark = palette(cx).dark;
            for window in cx.windows() {
                let _ = window.update(cx, |_, window, _| {
                    window_control::set_dark_frame(window, dark);
                });
            }
        })
    })
    .detach();
}

pub fn window_background(cx: &App) -> WindowBackgroundAppearance {
    if palette(cx).mica {
        WindowBackgroundAppearance::MicaBackdrop
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

struct Fonts {
    text: &'static str,
    display: &'static str,
    icons: &'static str,
}

static FONTS: OnceLock<Fonts> = OnceLock::new();

/// As fontes do Windows 11 não existem no Windows 10.
fn load_fonts(cx: &App) -> &'static Fonts {
    FONTS.get_or_init(|| {
        let installed = cx.text_system().all_font_names();
        let pick = |preferred: &'static str, fallback: &'static str| {
            if installed.iter().any(|name| name == preferred) {
                preferred
            } else {
                fallback
            }
        };
        Fonts {
            text: pick("Segoe UI Variable Text", "Segoe UI"),
            display: pick("Segoe UI Variable Display", "Segoe UI"),
            icons: pick("Segoe Fluent Icons", "Segoe MDL2 Assets"),
        }
    })
}

pub fn display_font() -> &'static str {
    FONTS.get().map_or("Segoe UI", |fonts| fonts.display)
}

pub fn icon_font() -> &'static str {
    FONTS.get().map_or("Segoe MDL2 Assets", |fonts| fonts.icons)
}

fn apply(p: Palette, preference: Option<ThemePreference>, cx: &mut App) {
    let text_font = load_fonts(cx).text;
    cx.set_global(ActiveTheme {
        palette: p,
        preference,
    });

    let mode = if p.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = text_font.into();
        theme.radius = px(4.);
        theme.radius_lg = px(7.);

        let colors = &mut theme.colors;
        // A raiz da janela pinta esta cor sobre o Mica.
        colors.background = if p.mica {
            p.background.opacity(0.)
        } else {
            p.background
        };
        colors.foreground = p.text;
        colors.border = p.stroke;
        colors.input = p.stroke;
        colors.primary = p.accent;
        colors.primary_hover = p.accent.opacity(0.9);
        colors.primary_active = p.accent.opacity(0.8);
        colors.primary_foreground = p.on_accent;
        colors.secondary = p.control;
        colors.secondary_hover = p.control_hover;
        colors.secondary_active = p.control_pressed;
        colors.secondary_foreground = p.text;
        colors.accent = p.control_hover;
        colors.accent_foreground = p.text;
        colors.popover = p.flyout;
        colors.popover_foreground = p.text;
        colors.muted = p.card;
        colors.muted_foreground = p.muted;
        colors.ring = p.accent;
        colors.caret = p.accent;
        colors.selection = p.accent.opacity(0.35);
        colors.danger = rgb(DANGER_FILL).into();
        colors.danger_hover = color_alpha(DANGER_FILL, 0.9);
        colors.danger_foreground = rgb(0xffffff).into();
        colors.slider_bar = p.accent;
        colors.slider_thumb = p.accent;
        colors.scrollbar = p.background.opacity(0.);
        colors.scrollbar_thumb = p.muted.opacity(0.45);
        colors.scrollbar_thumb_hover = p.muted;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_text_is_readable_on_light_and_dark_accents() {
        assert_eq!(readable_over(0x4cc2ff), 0x000000);
        assert_eq!(readable_over(0xffd700), 0x000000);
        assert_eq!(readable_over(0x0067c0), 0xffffff);
        assert_eq!(readable_over(0x5b1e7a), 0xffffff);
    }

    #[gpui_kit::test]
    fn fixed_theme_ignores_the_system(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            // Um destaque que o Windows não usa por padrão.
            let fixed = Palette::new(false, 0x123456, false);
            apply_fixed_theme(fixed, cx);
            sync_with_system(cx);
            assert_eq!(palette(cx), fixed);
        });
    }

    #[gpui_kit::test]
    fn sync_restores_the_system_theme(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let system = ThemePreference::System;
            apply(Palette::new(false, 0x123456, false), Some(system), cx);
            sync_with_system(cx);
            assert_eq!(palette(cx), Palette::from_preference(system));
        });
    }

    #[gpui_kit::test]
    fn chosen_theme_survives_a_system_change(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            for (preference, dark) in [
                (ThemePreference::Light, false),
                (ThemePreference::Dark, true),
            ] {
                apply_preference(preference, cx);
                sync_with_system(cx);
                assert_eq!(palette(cx).dark, dark);
            }
        });
    }
}

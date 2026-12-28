use std::sync::{Arc, OnceLock};

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Image, ImageFormat, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, WindowControlArea, div, img, px,
    rgb,
};

use crate::platform::window_control;
use crate::services::updater::UpdateStatus;
use crate::ui::app::{ActiveTab, RdpManagerApp};
use crate::ui::tab_bar::render_tabs;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{ButtonKind, COMPACT_HEIGHT, button, glyph, icon};

/// Altura da única faixa acima da sessão encaixada.
pub const TITLE_BAR_HEIGHT: f32 = 40.;

const CAPTION_BUTTON_WIDTH: f32 = 46.;
const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");
/// Desenhado neste tamanho: reduzir o ícone grande serrilha as bordas.
const SMALL_ICON_PNG: &[u8] = include_bytes!("../../assets/tray-icon.png");

pub fn app_icon_image() -> Arc<Image> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    ICON.get_or_init(|| png_image(APP_ICON_PNG)).clone()
}

pub fn small_app_icon_image() -> Arc<Image> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    ICON.get_or_init(|| png_image(SMALL_ICON_PNG)).clone()
}

fn png_image(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

pub fn render_title_bar(
    app: &RdpManagerApp,
    window: &mut Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let update_button = update_label(&app.update_status)
        .map(|(label, tooltip)| render_update_button(label, tooltip, &p, cx));

    let has_docked_tabs = !app.docked_tabs.is_empty();
    let session_tools = match &app.active_tab {
        ActiveTab::Session(id) => app
            .sessions
            .get(id)
            .cloned()
            .map(|session| session.update(cx, |s, cx| s.render_docked_tools(cx))),
        ActiveTab::Connections => None,
    };

    // A área de arraste não pode envolver as abas: o Windows trataria o clique nelas como
    // clique na barra de título.
    let drag_region = div()
        .id("titlebar-drag-region")
        .h_full()
        .pl(px(16.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .flex_shrink_0()
        .window_control_area(WindowControlArea::Drag)
        .child(img(small_app_icon_image()).size(px(18.)));

    div()
        .h(px(TITLE_BAR_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .map(|el| {
            if has_docked_tabs {
                el.child(drag_region.pr(px(12.)))
                    .child(render_tabs(app, cx))
                    .child(
                        div()
                            .id("titlebar-drag-spacer")
                            .flex_1()
                            .min_w(px(40.))
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
            } else {
                el.child(
                    drag_region
                        .flex_1()
                        .child(div().text_xs().child("Windows RDP Manager")),
                )
            }
        })
        .when_some(update_button, |el, button| el.child(button))
        .when_some(session_tools, |el, tools| {
            el.child(div().flex_shrink_0().mr(px(8.)).child(tools))
        })
        .child(caption_buttons(
            window,
            &p,
            cx.listener(|this, _, window, _| this.handle_titlebar_minimize(window)),
            cx.listener(|this, _, window, cx| this.handle_titlebar_close(window, cx)),
        ))
        .into_any_element()
}

/// Minimizar, maximizar e fechar, iguais em todas as janelas do aplicativo.
pub fn caption_buttons(
    window: &Window,
    p: &Palette,
    on_minimize: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let is_maximized =
        window_control::hwnd_from_window(window).is_some_and(window_control::is_window_maximized);
    let (zoom_glyph, zoom_label) = if is_maximized {
        (glyph::RESTORE, "Restaurar")
    } else {
        (glyph::MAXIMIZE, "Maximizar")
    };

    div()
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_row()
        .child(caption_button(
            "win-minimize",
            glyph::MINIMIZE,
            "Minimizar",
            false,
            p,
            on_minimize,
        ))
        .child(caption_button(
            "win-maximize",
            zoom_glyph,
            zoom_label,
            false,
            p,
            |_, window, _| {
                if let Some(hwnd) = window_control::hwnd_from_window(window) {
                    window_control::toggle_maximize(hwnd);
                } else {
                    window.zoom_window();
                }
                window.refresh();
            },
        ))
        .child(caption_button(
            "win-close",
            glyph::CLOSE,
            "Fechar",
            true,
            p,
            on_close,
        ))
        .into_any_element()
}

fn caption_button(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    close: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = *p;
    div()
        .id(id)
        .w(px(CAPTION_BUTTON_WIDTH))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| {
            if close {
                s.bg(rgb(theme::DANGER_FILL)).text_color(rgb(0xffffff))
            } else {
                s.bg(p.control_hover)
            }
        })
        .active(move |s| {
            if close {
                s.bg(theme::color_alpha(theme::DANGER_FILL, 0.9))
            } else {
                s.bg(p.control_pressed)
            }
        })
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .on_click(on_click)
        .child(icon(glyph, 10.))
        .into_any_element()
}

fn update_label(status: &UpdateStatus) -> Option<(String, &'static str)> {
    match status {
        UpdateStatus::Available(release) => Some((
            format!("Atualização v{}", release.version),
            "Nova atualização disponível: clique para ver detalhes",
        )),
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
        } => {
            let label = if *total > 0 {
                let percent = ((*downloaded as f64 / *total as f64) * 100.0).round() as u64;
                format!("Baixando v{} ({percent}%)", release.version)
            } else {
                format!("Baixando v{}...", release.version)
            };
            Some((label, "Baixando a atualização: clique para acompanhar"))
        }
        UpdateStatus::ReadyToInstall { release, .. } => Some((
            format!("Reiniciar para v{}", release.version),
            "Atualização baixada: clique para reiniciar e instalar",
        )),
        UpdateStatus::Installing(release) => Some((
            format!("Instalando v{}...", release.version),
            "Aplicando a atualização...",
        )),
        _ => None,
    }
}

fn render_update_button(
    label: String,
    tooltip: &'static str,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    button(
        "titlebar-update",
        ButtonKind::Standard,
        Some(glyph::DOWNLOAD),
        label,
        COMPACT_HEIGHT,
        p,
    )
    .mr(px(8.))
    .text_xs()
    .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
    .on_click(cx.listener(|this, _, _, cx| {
        this.is_update_modal_open = true;
        cx.notify();
    }))
    .into_any_element()
}

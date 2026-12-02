use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Image, ImageFormat, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, img, px, rgb,
};

use crate::platform::window_control;
use crate::services::updater::UpdateStatus;
use crate::ui::app::RdpManagerApp;
use crate::ui::theme;

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

pub fn app_icon_image() -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, APP_ICON_PNG.to_vec()))
}

pub fn render_title_bar(
    app: &RdpManagerApp,
    window: &mut Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let is_maximized = window_control::hwnd_from_window(window)
        .is_some_and(window_control::is_window_maximized);

    let update_pill: Option<AnyElement> = match &app.update_status {
        UpdateStatus::Available(rel) => Some(render_update_pill(
            format!("Atualização v{}", rel.version),
            "Nova atualização disponível — clique para ver detalhes",
            theme::EMERALD_950,
            theme::EMERALD_800,
            theme::EMERALD_400,
            cx,
        )),
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
        } => {
            let label = if *total > 0 {
                let pct = ((*downloaded as f64 / *total as f64) * 100.0).round() as u64;
                format!("Baixando v{} ({pct}%)", release.version)
            } else {
                format!("Baixando v{}...", release.version)
            };
            Some(render_update_pill(
                label,
                "Download de atualização em andamento — clique para acompanhar",
                theme::BLUE_950,
                theme::BLUE_900,
                theme::BLUE_300,
                cx,
            ))
        }
        UpdateStatus::ReadyToInstall { release, .. } => Some(render_update_pill(
            format!("Reiniciar p/ v{}", release.version),
            "Atualização baixada — clique para reiniciar e instalar",
            theme::EMERALD_950,
            theme::EMERALD_800,
            theme::EMERALD_400,
            cx,
        )),
        UpdateStatus::Installing(rel) => Some(render_update_pill(
            format!("Instalando v{}...", rel.version),
            "Aplicando atualização...",
            theme::EMERALD_950,
            theme::EMERALD_800,
            theme::EMERALD_400,
            cx,
        )),
        _ => None,
    };

    div()
        .h(px(40.))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(theme::color_alpha(theme::BG_TITLEBAR, 0.95))
        .border_b_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .pl(px(12.))
        .child(
            div()
                .id("titlebar-drag-region")
                .flex_1()
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .window_control_area(WindowControlArea::Drag)
                .child(
                    img(app_icon_image())
                        .w(px(20.))
                        .h(px(20.))
                        .rounded(px(4.)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_SLATE_200))
                        .child("Windows RDP Manager"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(theme::color_alpha(theme::BLUE_950, 0.65))
                        .border_1()
                        .border_color(theme::color_alpha(theme::BLUE_900, 0.5))
                        .text_color(rgb(theme::BLUE_400))
                        .text_size(px(10.))
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .child(
                            Icon::new(IconName::ShieldCheck)
                                .size(px(12.))
                                .text_color(rgb(theme::BLUE_400)),
                        )
                        .child("DPAPI Protegido"),
                ),
        )
        .when_some(update_pill, |el, pill| el.child(pill))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h_full()
                .child(
                    div()
                        .id("win-minimize")
                        .w(px(36.))
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .hover(|s| s.bg(rgb(theme::BG_SLATE_800)).text_color(rgb(theme::TEXT_WHITE)))
                        .tooltip(|window, cx| Tooltip::new("Minimizar").build(window, cx))
                        .on_click(cx.listener(|this, _, window, _| {
                            this.handle_titlebar_minimize(window);
                        }))
                        .child(Icon::new(IconName::Minus).size(px(14.))),
                )
                .child(
                    div()
                        .id("win-maximize")
                        .w(px(36.))
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .hover(|s| s.bg(rgb(theme::BG_SLATE_800)).text_color(rgb(theme::TEXT_WHITE)))
                        .tooltip(move |window, cx| {
                            Tooltip::new(if is_maximized {
                                "Restaurar"
                            } else {
                                "Maximizar"
                            })
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|_, _, window, cx| {
                            if let Some(hwnd) = window_control::hwnd_from_window(window) {
                                window_control::toggle_maximize(hwnd);
                            } else {
                                window.zoom_window();
                            }
                            cx.notify();
                        }))
                        .child(
                            Icon::new(if is_maximized {
                                IconName::Copy
                            } else {
                                IconName::Square
                            })
                            .size(px(12.)),
                        ),
                )
                .child(
                    div()
                        .id("win-close")
                        .w(px(36.))
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .hover(|s| s.bg(rgb(theme::RED_600)).text_color(rgb(theme::TEXT_WHITE)))
                        .tooltip(|window, cx| Tooltip::new("Fechar").build(window, cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.handle_titlebar_close(window, cx);
                        }))
                        .child(Icon::new(IconName::X).size(px(15.))),
                ),
        )
        .into_any_element()
}

fn render_update_pill(
    label: String,
    tooltip_text: &'static str,
    bg_color: u32,
    border_color: u32,
    text_color: u32,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    div()
        .id("titlebar-update-pill")
        .mr(px(8.))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(theme::color_alpha(bg_color, 0.85))
        .border_1()
        .border_color(theme::color_alpha(border_color, 0.85))
        .hover(move |s| s.bg(rgb(bg_color)).border_color(rgb(text_color)))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.))
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(text_color))
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(tooltip_text).build(window, cx))
        .on_click(cx.listener(|this, _, _, cx| {
            this.is_update_modal_open = true;
            cx.notify();
        }))
        .child(Icon::new(IconName::Download).size(px(12.)).text_color(rgb(text_color)))
        .child(label)
        .into_any_element()
}

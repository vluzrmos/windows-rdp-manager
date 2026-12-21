use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::ui::app::{RdpManagerApp, ViewMode};
use crate::ui::theme;

pub fn render_header(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let available_tags: Vec<String> = app
        .connections
        .iter()
        .flat_map(|c| c.tags.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let search_has_text = !app.search_query.is_empty();

    div()
        .h(px(64.))
        .w_full()
        .px(px(24.))
        .flex_shrink_0()
        .border_b_1()
        .border_color(theme::color_alpha(theme::BORDER_SLATE_800, 0.85))
        .bg(theme::color_alpha(theme::BG_TITLEBAR, 0.55))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.))
        // Search Box
        .child(
            div()
                .flex_1()
                .max_w(px(440.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::BG_SLATE_900, 0.9))
                .border_1()
                .border_color(theme::color_alpha(theme::BORDER_SLATE_700, 0.65))
                .child(
                    Icon::new(IconName::Search)
                        .size(px(15.))
                        .text_color(rgb(theme::TEXT_SLATE_400)),
                )
                .child(
                    div().flex_1().child(
                        Input::new(&app.search_input)
                            .appearance(false)
                            .bordered(false),
                    ),
                )
                .child(if search_has_text {
                    div()
                        .id("clear-search")
                        .cursor_pointer()
                        .p(px(2.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .hover(|s| s.text_color(rgb(theme::TEXT_WHITE)))
                        .tooltip(|window, cx| Tooltip::new("Limpar busca").build(window, cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search_query.clear();
                            this.search_input
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            cx.notify();
                        }))
                        .child(Icon::new(IconName::X).size(px(14.)))
                        .into_any_element()
                } else {
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(rgb(theme::BG_SLATE_800))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_700))
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child("Ctrl K")
                        .into_any_element()
                }),
        )
        // Tag chips
        .when(!available_tags.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .overflow_hidden()
                    .max_w(px(320.))
                    .when(app.selected_tag.is_some(), |d| {
                        d.child(
                            div()
                                .id("clear-tag")
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(9999.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .text_color(rgb(theme::TEXT_SLATE_300))
                                .text_size(px(11.))
                                .cursor_pointer()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .hover(|s| s.bg(rgb(theme::BG_SLATE_700)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_tag = None;
                                    cx.notify();
                                }))
                                .child("Todas tags")
                                .child(Icon::new(IconName::X).size(px(11.))),
                        )
                    })
                    .children(available_tags.into_iter().enumerate().map(|(idx, tag)| {
                        let is_selected = app.selected_tag.as_deref() == Some(tag.as_str());
                        let tag_click = tag.clone();
                        div()
                            .id(("header-tag", idx))
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(9999.))
                            .text_size(px(11.))
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .cursor_pointer()
                            .when(is_selected, |s| {
                                s.bg(rgb(theme::BLUE_600))
                                    .text_color(rgb(theme::TEXT_WHITE))
                            })
                            .when(!is_selected, |s| {
                                s.bg(rgb(theme::BG_SLATE_900))
                                    .border_1()
                                    .border_color(rgb(theme::BORDER_SLATE_800))
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .hover(|h| h.text_color(rgb(theme::TEXT_SLATE_200)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected_tag.as_deref() == Some(tag_click.as_str()) {
                                    this.selected_tag = None;
                                } else {
                                    this.selected_tag = Some(tag_click.clone());
                                }
                                cx.notify();
                            }))
                            .child(format!("#{tag}"))
                    })),
            )
        })
        // Right Action Controls
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .flex_shrink_0()
                .when(!app.settings.disable_ping_status, |el| {
                    let checking = app.is_checking_ping;
                    el.child(
                        div()
                            .id("refresh-ping-btn")
                            .p(px(8.))
                            .rounded(px(8.))
                            .bg(rgb(theme::BG_SLATE_900))
                            .border_1()
                            .border_color(rgb(theme::BORDER_SLATE_800))
                            .text_color(rgb(if checking {
                                theme::BLUE_400
                            } else {
                                theme::TEXT_SLATE_300
                            }))
                            .when(!checking, |s| {
                                s.cursor_pointer().hover(|h| {
                                    h.bg(rgb(theme::BG_SLATE_800))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                            })
                            .tooltip(move |window, cx| {
                                Tooltip::new(if checking {
                                    "Verificando status..."
                                } else {
                                    "Atualizar status (F5)"
                                })
                                .build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.is_checking_ping {
                                    this.trigger_batch_ping(cx);
                                }
                            }))
                            .child(Icon::new(IconName::RefreshCw).size(px(15.))),
                    )
                })
                // Modo encaixado global
                .child({
                    let docked = app.settings.always_dock_connections;
                    div()
                        .id("dock-mode-btn")
                        .p(px(8.))
                        .rounded(px(8.))
                        .border_1()
                        .cursor_pointer()
                        .when(docked, |s| {
                            s.bg(theme::color_alpha(theme::BLUE_600, 0.25))
                                .border_color(rgb(theme::BLUE_500))
                                .text_color(rgb(theme::BLUE_300))
                                .hover(|h| h.bg(theme::color_alpha(theme::BLUE_600, 0.4)))
                        })
                        .when(!docked, |s| {
                            s.bg(rgb(theme::BG_SLATE_900))
                                .border_color(rgb(theme::BORDER_SLATE_800))
                                .text_color(rgb(theme::TEXT_SLATE_300))
                                .hover(|h| {
                                    h.bg(rgb(theme::BG_SLATE_800))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                        })
                        .tooltip(move |window, cx| {
                            Tooltip::new(if docked {
                                "Modo encaixado ativo: toda nova conexão abre em aba"
                            } else {
                                "Modo encaixado: abrir toda nova conexão em aba"
                            })
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_always_dock_connections(cx);
                        }))
                        .child(Icon::new(IconName::PanelTop).size(px(15.)))
                })
                // View Mode Toggle
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .p(px(2.))
                        .rounded(px(8.))
                        .bg(rgb(theme::BG_SLATE_900))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_800))
                        .child(view_toggle_btn(
                            "view-grid-btn",
                            IconName::LayoutGrid,
                            "Visualização em grade",
                            app.view_mode == ViewMode::Grid,
                            cx.listener(|this, _, _, cx| {
                                this.view_mode = ViewMode::Grid;
                                cx.notify();
                            }),
                        ))
                        .child(view_toggle_btn(
                            "view-list-btn",
                            IconName::List,
                            "Visualização em lista",
                            app.view_mode == ViewMode::List,
                            cx.listener(|this, _, _, cx| {
                                this.view_mode = ViewMode::List;
                                cx.notify();
                            }),
                        )),
                )
                // New Connection CTA
                .child(
                    div()
                        .id("new-connection-btn")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .bg(rgb(theme::BLUE_600))
                        .hover(|s| s.bg(rgb(theme::BLUE_500)))
                        .text_color(rgb(theme::TEXT_WHITE))
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_new_connection_modal(window, cx);
                        }))
                        .child(Icon::new(IconName::Plus).size(px(15.)))
                        .child("Nova Conexão"),
                ),
        )
        .into_any_element()
}

fn view_toggle_btn(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .p(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(active, |s| {
            s.bg(rgb(theme::BG_SLATE_800))
                .text_color(rgb(theme::BLUE_400))
        })
        .when(!active, |s| {
            s.text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.text_color(rgb(theme::TEXT_SLATE_200)))
        })
        .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
        .on_click(on_click)
        .child(Icon::new(icon).size(px(15.)))
        .into_any_element()
}

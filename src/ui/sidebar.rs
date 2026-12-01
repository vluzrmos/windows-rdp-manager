use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::ui::app::{GROUP_ALL, GROUP_FAVORITES, RdpManagerApp};
use crate::ui::theme;

pub fn render_sidebar(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let total_count = app.connections.len();
    let favorite_count = app.connections.iter().filter(|c| c.is_favorite).count();

    let groups: Vec<String> = app
        .connections
        .iter()
        .map(|c| c.effective_group().to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut online_count = 0usize;
    let mut offline_count = 0usize;
    if !app.settings.disable_ping_status {
        for c in &app.connections {
            if c.is_inactive {
                continue;
            }
            let key = format!("{}:{}", c.host, c.effective_port());
            if let Some(res) = app.ping_results.get(&key) {
                if res.online {
                    online_count += 1;
                } else {
                    offline_count += 1;
                }
            }
        }
    }

    let is_all = app.selected_group == GROUP_ALL;
    let is_fav = app.selected_group == GROUP_FAVORITES;

    div()
        .w(px(256.))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_between()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_r_1()
        .border_color(theme::color_alpha(theme::BORDER_SLATE_800, 0.85))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(16.))
                // Online / Offline Summary
                .when(!app.settings.disable_ping_status, |el| {
                    el.child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap(px(8.))
                            .child(stat_box("Online", online_count, theme::EMERALD_400))
                            .child(stat_box("Offline", offline_count, theme::ROSE_400)),
                    )
                })
                // Main categories
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .id("nav-all")
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .when(is_all, |s| {
                                    s.bg(rgb(theme::BLUE_600))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                                .when(!is_all, |s| {
                                    s.text_color(rgb(theme::TEXT_SLATE_300)).hover(|h| {
                                        h.bg(theme::color_alpha(theme::BG_SLATE_800, 0.6))
                                            .text_color(rgb(theme::TEXT_WHITE))
                                    })
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_group = GROUP_ALL.to_string();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(Icon::new(IconName::Server).size(px(15.)))
                                        .child("Todas as Conexões"),
                                )
                                .child(count_badge(total_count, is_all, theme::BLUE_500)),
                        )
                        .child(
                            div()
                                .id("nav-favorites")
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .when(is_fav, |s| {
                                    s.bg(theme::color_alpha(theme::AMBER_600, 0.8))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                                .when(!is_fav, |s| {
                                    s.text_color(rgb(theme::TEXT_SLATE_300)).hover(|h| {
                                        h.bg(theme::color_alpha(theme::BG_SLATE_800, 0.6))
                                            .text_color(rgb(theme::TEXT_WHITE))
                                    })
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_group = GROUP_FAVORITES.to_string();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(
                                            Icon::new(IconName::Star)
                                                .size(px(15.))
                                                .text_color(rgb(theme::AMBER_400)),
                                        )
                                        .child("Favoritos"),
                                )
                                .child(count_badge(favorite_count, is_fav, theme::AMBER_600)),
                        ),
                )
                // Groups
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px(px(8.))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .child("GRUPOS"),
                                )
                                .child(
                                    div()
                                        .id("sidebar-add-group")
                                        .p(px(4.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .hover(|s| {
                                            s.bg(rgb(theme::BG_SLATE_800))
                                                .text_color(rgb(theme::TEXT_WHITE))
                                        })
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Nova conexão").build(window, cx)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_new_connection_modal(window, cx);
                                        }))
                                        .child(Icon::new(IconName::Plus).size(px(14.))),
                                ),
                        )
                        .child(if groups.is_empty() {
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SLATE_500))
                                .child("Nenhum grupo cadastrado")
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(groups.into_iter().enumerate().map(|(idx, group)| {
                                    let count = app
                                        .connections
                                        .iter()
                                        .filter(|c| c.effective_group() == group)
                                        .count();
                                    let selected = app.selected_group == group;
                                    let group_for_click = group.clone();
                                    div()
                                        .id(("sidebar-group", idx))
                                        .w_full()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .px(px(12.))
                                        .py(px(6.))
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .text_xs()
                                        .when(selected, |s| {
                                            s.bg(rgb(theme::BG_SLATE_800))
                                                .text_color(rgb(theme::BLUE_400))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .border_l_2()
                                                .border_color(rgb(theme::BLUE_500))
                                        })
                                        .when(!selected, |s| {
                                            s.text_color(rgb(theme::TEXT_SLATE_400)).hover(|h| {
                                                h.bg(theme::color_alpha(theme::BG_SLATE_800, 0.45))
                                                    .text_color(rgb(theme::TEXT_SLATE_200))
                                            })
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_group = group_for_click.clone();
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.))
                                                .overflow_hidden()
                                                .child(
                                                    Icon::new(IconName::Folder)
                                                        .size(px(14.))
                                                        .text_color(rgb(if selected {
                                                            theme::BLUE_400
                                                        } else {
                                                            theme::TEXT_SLATE_500
                                                        })),
                                                )
                                                .child(div().truncate().child(group)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(rgb(theme::TEXT_SLATE_500))
                                                .child(count.to_string()),
                                        )
                                }))
                                .into_any_element()
                        }),
                ),
        )
        // Bottom Actions
        .child(
            div()
                .p(px(12.))
                .border_t_1()
                .border_color(theme::color_alpha(theme::BORDER_SLATE_800, 0.85))
                .bg(theme::color_alpha(theme::BG_SLATE_950, 0.4))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(sidebar_footer_btn(
                    "sidebar-export-import",
                    IconName::CloudDownload,
                    "Backup & Exportar",
                    cx.listener(|this, _, window, cx| {
                        this.open_export_import_modal(window, cx);
                    }),
                ))
                .child(sidebar_footer_btn(
                    "sidebar-settings",
                    IconName::Settings,
                    "Configurações",
                    cx.listener(|this, _, window, cx| {
                        this.open_settings_modal(window, cx);
                    }),
                ))
                .child(sidebar_footer_btn(
                    "sidebar-about",
                    IconName::Info,
                    "Sobre",
                    cx.listener(|this, _, _, cx| {
                        this.open_about_modal(cx);
                    }),
                )),
        )
        .into_any_element()
}

fn stat_box(label: &str, count: usize, count_color: u32) -> AnyElement {
    div()
        .p(px(10.))
        .rounded(px(8.))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
        .border_1()
        .border_color(theme::color_alpha(theme::BORDER_SLATE_800, 0.65))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(rgb(count_color))
                .child(count.to_string()),
        )
        .into_any_element()
}

fn count_badge(count: usize, active: bool, active_bg: u32) -> AnyElement {
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(9999.))
        .text_size(px(11.))
        .bg(if active {
            theme::color_alpha(active_bg, 0.5)
        } else {
            rgb(theme::BG_SLATE_800).into()
        })
        .text_color(rgb(if active {
            theme::TEXT_WHITE
        } else {
            theme::TEXT_SLATE_400
        }))
        .child(count.to_string())
        .into_any_element()
}

fn sidebar_footer_btn(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_xs()
        .text_color(rgb(theme::TEXT_SLATE_300))
        .hover(|s| {
            s.bg(theme::color_alpha(theme::BG_SLATE_800, 0.6))
                .text_color(rgb(theme::TEXT_WHITE))
        })
        .on_click(on_click)
        .child(
            Icon::new(icon)
                .size(px(15.))
                .text_color(rgb(theme::TEXT_SLATE_400)),
        )
        .child(label)
        .into_any_element()
}

use gpui_kit::Window;
use gpui_kit::prelude::FluentBuilder as _;

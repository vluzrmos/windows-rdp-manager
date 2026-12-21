use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::platform::AppEvent;
use crate::ui::app::{ActiveTab, RdpManagerApp};
use crate::ui::rdp_session::status_badge_info;
use crate::ui::theme;

/// Aba "Conexões" e abas das sessões encaixadas, exibidas dentro da barra de título.
pub fn render_tabs(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let is_connections_active = matches!(app.active_tab, ActiveTab::Connections);

    div()
        .h_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .id("tab-connections")
                .h(px(28.))
                .px(px(12.))
                .rounded(px(6.))
                .bg(if is_connections_active {
                    rgb(theme::BG_SLATE_800).into()
                } else {
                    theme::color_alpha(theme::BG_SLATE_800, 0.25)
                })
                .hover(|s| {
                    s.bg(if is_connections_active {
                        rgb(theme::BG_SLATE_800).into()
                    } else {
                        theme::color_alpha(theme::BG_SLATE_800, 0.55)
                    })
                })
                .border_1()
                .border_color(if is_connections_active {
                    rgb(theme::BLUE_500)
                } else {
                    rgb(theme::BORDER_SLATE_800)
                })
                .text_color(if is_connections_active {
                    rgb(theme::TEXT_WHITE)
                } else {
                    rgb(theme::TEXT_SLATE_400)
                })
                .text_size(px(12.))
                .font_weight(if is_connections_active {
                    gpui_kit::FontWeight::SEMIBOLD
                } else {
                    gpui_kit::FontWeight::MEDIUM
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_tab(ActiveTab::Connections, window, cx);
                }))
                .child(
                    Icon::new(IconName::LayoutGrid)
                        .size(px(13.))
                        .text_color(if is_connections_active {
                            rgb(theme::BLUE_400)
                        } else {
                            rgb(theme::TEXT_SLATE_400)
                        }),
                )
                .child("Conexões"),
        )
        .child(
            div()
                .id("session-tabs")
                .h_full()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .overflow_x_scroll()
                .track_scroll(&app.tab_scroll)
                .children(app.docked_tabs.iter().filter_map(|id| {
                    let entity = app.sessions.get(id)?;
                    let session = entity.read(cx);
                    let is_active = matches!(&app.active_tab, ActiveTab::Session(active_id) if active_id == id);
                    let (dot_color, status_label) = status_badge_info(&session.status, session.frame_size);
                    let details = SharedString::from(format!(
                        "{} • {}:{} • {}",
                        session.conn.name, session.conn.host, session.conn.port, status_label
                    ));
                    let group = SharedString::from(format!("rdp-tab-group-{id}"));
                    let tab_id = id.clone();
                    let click_id = id.clone();
                    let undock_id = id.clone();
                    let close_id = id.clone();
                    let tx_undock = app.app_tx.clone();
                    let tx_close = app.app_tx.clone();

                    // Só a aba ativa reserva espaço para os botões; nas demais eles surgem sobre o nome ao
                    // passar o mouse, para o nome continuar legível com muitas abas abertas.
                    let actions = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.))
                        .flex_shrink_0()
                        .when(!is_active, |el| {
                            el.absolute()
                                .right(px(4.))
                                .top(px(4.))
                                .rounded(px(4.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .invisible()
                                .group_hover(group.clone(), |s| s.visible())
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("tab-undock-{tab_id}")))
                                .size(px(18.))
                                .rounded(px(4.))
                                .hover(|s| s.bg(rgb(theme::BG_SLATE_700)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .tooltip(|window, cx| {
                                    Tooltip::new("Abrir em janela separada").build(window, cx)
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, _, _| {
                                    let _ = tx_undock.try_send(AppEvent::UndockSession(undock_id.clone()));
                                })
                                .child(
                                    Icon::new(IconName::ExternalLink)
                                        .size(px(11.))
                                        .text_color(rgb(theme::TEXT_SLATE_400)),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("tab-close-{tab_id}")))
                                .size(px(18.))
                                .rounded(px(4.))
                                .hover(|s| s.bg(theme::color_alpha(theme::ROSE_600, 0.3)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .tooltip(|window, cx| {
                                    Tooltip::new("Desconectar e fechar aba").build(window, cx)
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(move |_, _, _| {
                                    let _ = tx_close.try_send(AppEvent::CloseSession(close_id.clone()));
                                })
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(11.))
                                        .text_color(rgb(theme::TEXT_SLATE_400)),
                                ),
                        );

                    Some(
                        div()
                            .id(SharedString::from(format!("rdp-tab-{tab_id}")))
                            .group(group)
                            .relative()
                            .h(px(28.))
                            .min_w(px(if is_active { 130. } else { 72. }))
                            .max_w(px(230.))
                            .pl(px(10.))
                            .pr(px(if is_active { 6. } else { 10. }))
                            .rounded(px(6.))
                            .bg(if is_active {
                                rgb(theme::BG_SLATE_800).into()
                            } else {
                                theme::color_alpha(theme::BG_SLATE_800, 0.25)
                            })
                            .hover(|s| {
                                s.bg(if is_active {
                                    rgb(theme::BG_SLATE_800).into()
                                } else {
                                    theme::color_alpha(theme::BG_SLATE_800, 0.55)
                                })
                            })
                            .border_1()
                            .border_color(if is_active {
                                rgb(theme::BLUE_500)
                            } else {
                                rgb(theme::BORDER_SLATE_800)
                            })
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .tooltip(move |window, cx| Tooltip::new(details.clone()).build(window, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_tab(ActiveTab::Session(click_id.clone()), window, cx);
                            }))
                            .child(div().size(px(7.)).rounded_full().bg(rgb(dot_color)).flex_shrink_0())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .font_weight(if is_active {
                                        gpui_kit::FontWeight::SEMIBOLD
                                    } else {
                                        gpui_kit::FontWeight::MEDIUM
                                    })
                                    .text_color(if is_active {
                                        rgb(theme::TEXT_WHITE)
                                    } else {
                                        rgb(theme::TEXT_SLATE_300)
                                    })
                                    .truncate()
                                    .child(session.conn.name.clone()),
                            )
                            .child(actions),
                    )
                })),
        )
        .into_any_element()
}

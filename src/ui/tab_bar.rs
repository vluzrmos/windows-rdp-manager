use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, div, px,
};

use crate::platform::AppEvent;
use crate::ui::app::{ActiveTab, RdpManagerApp};
use crate::ui::rdp_session::status_badge_info;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{CONTROL_RADIUS, glyph, icon};

const TAB_HEIGHT: f32 = 30.;

/// Aba "Conexões" e abas das sessões encaixadas, exibidas dentro da barra de título.
pub fn render_tabs(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let p = theme::palette(cx);
    let is_connections_active = matches!(app.active_tab, ActiveTab::Connections);

    div()
        .h_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .child(
            tab("tab-connections", is_connections_active, &p)
                .px(px(12.))
                .flex_shrink_0()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_tab(ActiveTab::Connections, window, cx);
                }))
                .child(icon(glyph::GRID, 14.))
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
                .gap(px(4.))
                .overflow_x_scroll()
                .track_scroll(&app.tab_scroll)
                .children(app.docked_tabs.iter().filter_map(|id| {
                    let session = app.sessions.get(id)?.read(cx);
                    let is_active =
                        matches!(&app.active_tab, ActiveTab::Session(active) if active == id);
                    let (dot_color, status_label) =
                        status_badge_info(&session.status, session.frame_size, &p);
                    let details = SharedString::from(format!(
                        "{} • {}:{} • {}",
                        session.conn.name, session.conn.host, session.conn.port, status_label
                    ));
                    let group = SharedString::from(format!("rdp-tab-group-{id}"));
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
                                .rounded(px(CONTROL_RADIUS))
                                .bg(p.flyout)
                                .invisible()
                                .group_hover(group.clone(), |s| s.visible())
                        })
                        .child(tab_action(
                            SharedString::from(format!("tab-undock-{id}")),
                            glyph::OPEN_WINDOW,
                            "Abrir em janela separada",
                            &p,
                            move |_, _, _| {
                                let _ =
                                    tx_undock.try_send(AppEvent::UndockSession(undock_id.clone()));
                            },
                        ))
                        .child(tab_action(
                            SharedString::from(format!("tab-close-{id}")),
                            glyph::CLOSE,
                            "Desconectar e fechar aba",
                            &p,
                            move |_, _, _| {
                                let _ = tx_close.try_send(AppEvent::CloseSession(close_id.clone()));
                            },
                        ));

                    Some(
                        tab(SharedString::from(format!("rdp-tab-{id}")), is_active, &p)
                            .group(group)
                            .relative()
                            .min_w(px(if is_active { 140. } else { 76. }))
                            .max_w(px(230.))
                            .pl(px(12.))
                            .pr(px(if is_active { 4. } else { 12. }))
                            .tooltip(move |window, cx| {
                                Tooltip::new(details.clone()).build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_tab(ActiveTab::Session(click_id.clone()), window, cx);
                            }))
                            .child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(dot_color)
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(session.conn.name.clone()),
                            )
                            .child(actions),
                    )
                })),
        )
        .into_any_element()
}

fn tab(id: impl Into<ElementId>, active: bool, p: &Palette) -> Stateful<Div> {
    let p = *p;
    div()
        .id(id)
        .h(px(TAB_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .text_xs()
        .cursor_pointer()
        .map(|el| {
            if active {
                el.bg(p.card)
                    .border_color(p.stroke)
                    .font_weight(FontWeight::SEMIBOLD)
            } else {
                el.border_color(p.stroke.opacity(0.))
                    .text_color(p.muted)
                    .hover(move |s| s.bg(p.control_hover).text_color(p.text))
            }
        })
}

fn tab_action(
    id: SharedString,
    glyph: &'static str,
    label: &'static str,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = *p;
    div()
        .id(id)
        .size(px(20.))
        .rounded(px(CONTROL_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_color(p.text)
        .hover(move |s| s.bg(p.control_hover))
        .active(move |s| s.bg(p.control_pressed))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(icon(glyph, 10.))
        .into_any_element()
}

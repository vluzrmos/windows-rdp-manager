use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::models::RdpConnection;
use crate::ui::app::RdpManagerApp;
use crate::ui::connection_grid::{
    favorite_button, format_timestamp_pt_br, host_label, main_action_button, render_status,
    user_label,
};
use crate::ui::connection_menu::{is_menu_open, render_connection_menu};
use crate::ui::header::content_width;
use crate::ui::theme;
use crate::ui::widgets::{
    ButtonKind, CARD_RADIUS, COMPACT_HEIGHT, badge, card, glyph, icon_button,
};

const COL_STAR: f32 = 40.;
const COL_HOST: f32 = 160.;
const COL_STATUS: f32 = 92.;
const COL_GROUP: f32 = 128.;
const COL_LAST_ACCESS: f32 = 110.;
const COL_ACTIONS: f32 = 184.;
const COL_ACTIONS_COMPACT: f32 = 72.;

pub fn render_connection_list(
    app: &RdpManagerApp,
    filtered: &[&RdpConnection],
    window: &Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let show_status = !app.settings.disable_ping_status;
    // Colunas menos importantes saem antes de o nome ficar espremido.
    let width = content_width(window);
    let show_group = width >= 720.;
    let show_last_access = width >= 840.;
    // Sem espaço, "Conectar" vira ícone e "Editar" fica só no menu.
    let compact = width < 720.;
    let actions_width = px(if compact {
        COL_ACTIONS_COMPACT
    } else {
        COL_ACTIONS
    });

    let header = div()
        .w_full()
        .h(px(36.))
        .px(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .text_xs()
        .text_color(p.muted)
        .child(div().w(px(COL_STAR)).flex_shrink_0())
        .child(div().flex_1().min_w_0().pr(px(12.)).child("Nome"))
        .child(div().w(px(COL_HOST)).flex_shrink_0().child("Host"))
        .when(show_status, |el| {
            el.child(div().w(px(COL_STATUS)).flex_shrink_0().child("Status"))
        })
        .when(show_group, |el| {
            el.child(div().w(px(COL_GROUP)).flex_shrink_0().child("Grupo"))
        })
        .when(show_last_access, |el| {
            el.child(
                div()
                    .w(px(COL_LAST_ACCESS))
                    .flex_shrink_0()
                    .child("Último acesso"),
            )
        })
        .child(div().w(actions_width).flex_shrink_0());

    let rows: Vec<AnyElement> = filtered
        .iter()
        .enumerate()
        .map(|(idx, conn)| {
            let conn: &RdpConnection = conn;
            let connect_id = conn.id.clone();
            let edit = conn.clone();
            let inactive = conn.is_inactive;
            let muted = if inactive { p.disabled } else { p.muted };
            let menu_open = is_menu_open(app, conn);

            div()
                .id(("list-row", idx))
                .w_full()
                .min_h(px(52.))
                .px(px(8.))
                .py(px(6.))
                .border_t_1()
                .border_color(p.stroke)
                .flex()
                .flex_row()
                .items_center()
                .text_sm()
                .when(inactive, |el| el.bg(p.background).text_color(p.disabled))
                .when(idx + 1 == filtered.len(), |el| {
                    el.rounded_b(px(CARD_RADIUS - 1.))
                })
                .when(menu_open, |el| el.bg(p.control_hover))
                .hover(move |s| s.bg(p.control_hover))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if !inactive && event.click_count() == 2 {
                        this.connect_by_id(&connect_id, window, cx);
                    }
                }))
                .child(
                    div()
                        .w(px(COL_STAR))
                        .flex_shrink_0()
                        .child(favorite_button(conn, idx, &p, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pr(px(12.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(conn.name.clone()),
                        )
                        .when(inactive && !show_status, |el| {
                            el.child(badge("Inativa", &p))
                        })
                        .when(conn.experience.admin_console, |el| {
                            el.child(badge("Admin", &p))
                        }),
                )
                .child(
                    div()
                        .w(px(COL_HOST))
                        .flex_shrink_0()
                        .pr(px(12.))
                        .child(div().truncate().child(host_label(conn)))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .truncate()
                                .child(user_label(conn)),
                        ),
                )
                .when(show_status, |el| {
                    el.child(
                        div()
                            .w(px(COL_STATUS))
                            .flex_shrink_0()
                            .child(render_status(app, conn, &p)),
                    )
                })
                .when(show_group, |el| {
                    el.child(
                        div()
                            .w(px(COL_GROUP))
                            .flex_shrink_0()
                            .pr(px(12.))
                            .text_color(muted)
                            .truncate()
                            .child(conn.effective_group().to_string()),
                    )
                })
                .when(show_last_access, |el| {
                    el.child(
                        div()
                            .w(px(COL_LAST_ACCESS))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(muted)
                            .child(
                                conn.last_connected_at
                                    .map_or_else(|| "Nunca".to_string(), format_timestamp_pt_br),
                            ),
                    )
                })
                .child(
                    div()
                        .w(actions_width)
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(4.))
                        .child(main_action_button(app, conn, idx, compact, &p, cx))
                        .when(!compact, |el| {
                            el.child(
                                icon_button(
                                    ("list-edit", idx),
                                    ButtonKind::Subtle,
                                    glyph::EDIT,
                                    COMPACT_HEIGHT,
                                    &p,
                                )
                                .tooltip(|window, cx| Tooltip::new("Editar").build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_card_menu();
                                        this.open_edit_connection_modal(edit.clone(), window, cx);
                                    },
                                )),
                            )
                        })
                        .child(render_connection_menu(app, conn, idx, cx)),
                )
                .into_any_element()
        })
        .collect();

    card(&p)
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .children(rows)
        .into_any_element()
}

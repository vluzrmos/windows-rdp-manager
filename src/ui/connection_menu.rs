//! Botão "…" e menu de ações de uma conexão, iguais na lista e na grade.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, ClipboardItem, Context, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window, anchored, deferred,
    div, px,
};

use crate::models::RdpConnection;
use crate::ui::app::RdpManagerApp;
use crate::ui::theme::{self, Palette};
use crate::ui::toast::ToastKind;
use crate::ui::widgets::{ButtonKind, COMPACT_HEIGHT, CONTROL_RADIUS, glyph, icon, icon_button};

const MENU_WIDTH: f32 = 210.;

pub fn render_connection_menu(
    app: &RdpManagerApp,
    conn: &RdpConnection,
    idx: usize,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let open = is_menu_open(app, conn);
    let menu_id = conn.id.clone();

    div()
        .relative()
        .flex_shrink_0()
        .child(
            icon_button(
                ("conn-menu-btn", idx),
                ButtonKind::Subtle,
                glyph::MORE,
                COMPACT_HEIGHT,
                &p,
            )
            .when(open, |el| el.bg(p.control_hover))
            .tooltip(|window, cx| Tooltip::new("Mais ações").build(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.open_card_menu_id.as_deref() == Some(menu_id.as_str()) {
                    this.close_card_menu();
                } else {
                    this.open_card_menu_id = Some(menu_id.clone());
                }
                cx.notify();
            })),
        )
        .when(open, |el| {
            el.child(
                div()
                    .absolute()
                    .right_0()
                    .top(px(COMPACT_HEIGHT + 4.))
                    .child(
                        deferred(
                            anchored()
                                .anchor(Anchor::TopRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(render_menu(conn, idx, &p, cx)),
                        )
                        .with_priority(1),
                    ),
            )
        })
        .into_any_element()
}

pub fn is_menu_open(app: &RdpManagerApp, conn: &RdpConnection) -> bool {
    !app.has_open_modal() && app.open_card_menu_id.as_deref() == Some(conn.id.as_str())
}

fn render_menu(
    conn: &RdpConnection,
    idx: usize,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let address = conn.address_with_port();
    let (edit, duplicate, password, inactive) =
        (conn.clone(), conn.clone(), conn.clone(), conn.clone());
    let delete_id = conn.id.clone();

    div()
        .id(("conn-menu", idx))
        .w(px(MENU_WIDTH))
        .p(px(4.))
        .bg(p.flyout)
        .border_1()
        .border_color(p.stroke)
        .rounded(px(8.))
        .shadow_lg()
        .flex()
        .flex_col()
        .text_color(p.text)
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(menu_item(
            ("menu-edit", idx),
            glyph::EDIT,
            "Editar",
            false,
            p,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_card_menu();
                this.open_edit_connection_modal(edit.clone(), window, cx);
            }),
        ))
        .child(menu_item(
            ("menu-copy", idx),
            glyph::COPY,
            "Copiar endereço",
            false,
            p,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_card_menu();
                cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                this.show_toast("Endereço copiado!", ToastKind::Success, cx);
            }),
        ))
        .when(conn.has_password.unwrap_or(false), |el| {
            el.child(menu_item(
                ("menu-pwd", idx),
                glyph::PASSWORD,
                "Ver senha",
                false,
                p,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_card_menu();
                    this.open_password_modal(password.clone(), cx);
                }),
            ))
        })
        .child(menu_item(
            ("menu-dup", idx),
            glyph::DUPLICATE,
            "Duplicar",
            false,
            p,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_card_menu();
                this.open_duplicate_connection_modal(duplicate.clone(), window, cx);
            }),
        ))
        .child(menu_item(
            ("menu-inactive", idx),
            glyph::POWER,
            if conn.is_inactive {
                "Reativar conexão"
            } else {
                "Marcar como inativa"
            },
            false,
            p,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_card_menu();
                this.toggle_inactive(&inactive, cx);
            }),
        ))
        .child(div().my(px(4.)).h(px(1.)).bg(p.stroke))
        .child(menu_item(
            ("menu-del", idx),
            glyph::DELETE,
            "Excluir",
            true,
            p,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_card_menu();
                this.request_delete_connection(&delete_id, cx);
            }),
        ))
        .into_any_element()
}

fn menu_item(
    id: (&'static str, usize),
    glyph: &'static str,
    label: &'static str,
    danger: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let p = *p;
    div()
        .id(id)
        .w_full()
        .h(px(34.))
        .px(px(11.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(p.stroke.opacity(0.))
        .text_sm()
        .cursor_pointer()
        .tab_index(0)
        .when(danger, |el| el.text_color(p.danger))
        .hover(move |s| s.bg(p.control_hover))
        .active(move |s| s.bg(p.control_pressed))
        .focus_visible(move |s| s.border_color(p.text))
        .on_click(on_click)
        .child(icon(glyph, 14.))
        .child(label)
        .into_any_element()
}

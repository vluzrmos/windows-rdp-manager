use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, Div, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use zeroize::Zeroizing;

use crate::models::RdpConnection;
use crate::ui::app::RdpManagerApp;
use crate::ui::connection_grid::user_label;
use crate::ui::modals::{action_button, modal_backdrop, modal_footer, modal_header, rows_card};
use crate::ui::theme::{self, Palette};
use crate::ui::toast::ToastKind;
use crate::ui::widgets::{ButtonKind, CONTROL_HEIGHT, glyph, icon, icon_button};

pub struct PasswordModalState {
    pub connection: RdpConnection,
    pub password: Zeroizing<String>,
    pub show_plain: bool,
}

impl PasswordModalState {
    pub fn new(connection: RdpConnection, password: Zeroizing<String>) -> Self {
        Self {
            connection,
            password,
            show_plain: false,
        }
    }
}

pub fn render_password_modal(
    state: &PasswordModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let conn = &state.connection;
    let address = conn.address_with_port();
    let user = user_label(conn);
    let has_password = !state.password.is_empty();
    let password = if !has_password {
        "Sem senha salva".to_string()
    } else if state.show_plain {
        state.password.to_string()
    } else {
        "•".repeat(state.password.chars().count().clamp(8, 24))
    };

    let header = modal_header(
        "pwd-close",
        Some(
            div()
                .text_color(p.accent)
                .child(icon(glyph::PASSWORD, 28.))
                .into_any_element(),
        ),
        "Credenciais de acesso",
        conn.name.clone(),
        None,
        cx.listener(|this, _, _, cx| {
            this.password_modal = None;
            cx.notify();
        }),
        &p,
    );

    let copy_button = |id: &'static str,
                       tooltip: &'static str,
                       value: String,
                       done: &'static str,
                       cx: &mut Context<RdpManagerApp>| {
        icon_button(id, ButtonKind::Standard, glyph::COPY, CONTROL_HEIGHT, &p)
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                this.show_toast(done, ToastKind::Success, cx);
            }))
    };
    let copy_address = copy_button(
        "pwd-copy-host",
        "Copiar servidor",
        address.clone(),
        "Servidor copiado!",
        cx,
    );
    let copy_user = copy_button(
        "pwd-copy-user",
        "Copiar usuário",
        user.clone(),
        "Usuário copiado!",
        cx,
    );

    let show_plain = state.show_plain;
    let mut password_row = value_row("Senha", password, &p);
    if has_password {
        password_row = password_row.child(
            icon_button(
                "pwd-toggle-plain",
                ButtonKind::Subtle,
                if show_plain {
                    glyph::EYE_OFF
                } else {
                    glyph::EYE
                },
                CONTROL_HEIGHT,
                &p,
            )
            .tooltip(move |window, cx| {
                Tooltip::new(if show_plain {
                    "Ocultar senha"
                } else {
                    "Mostrar senha"
                })
                .build(window, cx)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(modal) = &mut this.password_modal {
                    modal.show_plain = !modal.show_plain;
                    cx.notify();
                }
            })),
        );
    }

    let mut user_row = value_row("Usuário", user, &p);
    if !conn.username.is_empty() {
        user_row = user_row.child(copy_user);
    }
    let body = div()
        .px(px(24.))
        .child(rows_card(
            vec![
                value_row("Servidor", address, &p)
                    .child(copy_address)
                    .into_any_element(),
                user_row.into_any_element(),
                password_row.into_any_element(),
            ],
            &p,
        ))
        .into_any_element();

    let footer = modal_footer(
        vec![action_button(
            "pwd-copy-btn",
            ButtonKind::Accent,
            Some(glyph::COPY),
            "Copiar senha",
            !has_password,
            cx.listener(|this, _, _, cx| {
                if let Some(modal) = &this.password_modal {
                    cx.write_to_clipboard(ClipboardItem::new_string(modal.password.to_string()));
                    this.show_toast("Senha copiada!", ToastKind::Success, cx);
                }
            }),
            &p,
        )],
        Some(action_button(
            "pwd-footer-close",
            ButtonKind::Subtle,
            None,
            "Fechar",
            false,
            cx.listener(|this, _, _, cx| {
                this.password_modal = None;
                cx.notify();
            }),
            &p,
        )),
    );

    modal_backdrop(
        "pwd-backdrop",
        440.,
        cx.listener(|this, _, _, cx| {
            this.password_modal = None;
            cx.notify();
        }),
        header,
        None,
        body,
        footer.into_any_element(),
        &p,
    )
}

fn value_row(label: &'static str, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .w_full()
        .min_h(px(56.))
        .px(px(16.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_xs().text_color(p.muted).child(label))
                .child(div().text_sm().child(value.into())),
        )
}

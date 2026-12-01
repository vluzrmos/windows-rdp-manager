use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};
use zeroize::Zeroizing;

use crate::models::{DEFAULT_RDP_PORT, RdpConnection};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{modal_backdrop, modal_header, secondary_btn};
use crate::ui::theme;
use crate::ui::toast::ToastKind;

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
    let host_with_port = format!(
        "{}:{}",
        state.connection.host,
        if state.connection.port == 0 {
            DEFAULT_RDP_PORT
        } else {
            state.connection.port
        }
    );
    let host_copy = host_with_port.clone();
    let user_display = if let Some(dom) = state
        .connection
        .domain
        .as_deref()
        .filter(|d| !d.is_empty())
    {
        format!("{dom}\\{}", state.connection.username)
    } else if !state.connection.username.is_empty() {
        state.connection.username.clone()
    } else {
        "Sem usuário".to_string()
    };

    let pwd_display = if state.password.is_empty() {
        "(Sem senha salva)".to_string()
    } else if state.show_plain {
        (*state.password).clone()
    } else {
        "•".repeat(state.password.chars().count().clamp(8, 24))
    };
    let has_pwd = !state.password.is_empty();
    let pwd_copy = (*state.password).clone();

    let header = modal_header(
        "pwd-close",
        IconName::KeyRound,
        theme::AMBER_400,
        theme::AMBER_400,
        theme::AMBER_400,
        "Credencial de Acesso",
        Some(format!("{} ({host_with_port})", state.connection.name)),
        None,
        cx.listener(|this, _, _, cx| {
            this.password_modal = None;
            cx.notify();
        }),
    );

    let body = div()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(14.))
        // Servidor
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child("Servidor (Host:Porta)"),
                )
                .child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(theme::BG_SLATE_900))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_800))
                        .text_xs()
                        .text_color(rgb(theme::TEXT_SLATE_200))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(host_with_port)
                        .child(
                            div()
                                .id("pwd-copy-host")
                                .cursor_pointer()
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .hover(|s| s.text_color(rgb(theme::TEXT_WHITE)))
                                .tooltip(|window, cx| {
                                    Tooltip::new("Copiar Host:Porta").build(window, cx)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        host_copy.clone(),
                                    ));
                                    this.show_toast("Host:Porta copiado!", ToastKind::Success, cx);
                                }))
                                .child(Icon::new(IconName::Copy).size(px(14.))),
                        ),
                ),
        )
        // Usuário
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child("Usuário"),
                )
                .child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(theme::BG_SLATE_900))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_800))
                        .text_xs()
                        .text_color(rgb(theme::TEXT_SLATE_200))
                        .child(user_display),
                ),
        )
        // Senha
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .child("Senha Descriptografada"),
                        )
                        .child(
                            div()
                                .id("pwd-toggle-plain")
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(rgb(theme::BLUE_400))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(m) = &mut this.password_modal {
                                        m.show_plain = !m.show_plain;
                                        cx.notify();
                                    }
                                }))
                                .child(Icon::new(if state.show_plain {
                                    IconName::EyeOff
                                } else {
                                    IconName::Eye
                                })
                                .size(px(12.)))
                                .child(if state.show_plain {
                                    "Ocultar"
                                } else {
                                    "Mostrar"
                                }),
                        ),
                )
                .child(
                    div()
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(rgb(theme::BG_SLATE_900))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_800))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SLATE_100))
                                .truncate()
                                .child(pwd_display),
                        )
                        .child(
                            div()
                                .id("pwd-copy-btn")
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .text_xs()
                                .text_color(rgb(theme::TEXT_WHITE))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if has_pwd {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            pwd_copy.clone(),
                                        ));
                                        this.show_toast(
                                            "Senha copiada para a área de transferência!",
                                            ToastKind::Success,
                                            cx,
                                        );
                                    }
                                }))
                                .child(Icon::new(IconName::Copy).size(px(13.)))
                                .child("Copiar"),
                        ),
                ),
        )
        .into_any_element();

    let footer = div()
        .px(px(24.))
        .py(px(16.))
        .border_t_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
        .flex()
        .flex_row()
        .justify_end()
        .child(secondary_btn(
            "pwd-footer-close",
            "Fechar",
            cx.listener(|this, _, _, cx| {
                this.password_modal = None;
                cx.notify();
            }),
        ))
        .into_any_element();

    modal_backdrop(
        "pwd-backdrop",
        448.,
        cx.listener(|this, _, _, cx| {
            this.password_modal = None;
            cx.notify();
        }),
        header,
        None,
        body,
        footer,
    )
}

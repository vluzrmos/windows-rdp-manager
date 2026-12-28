use gpui_kit::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, px};

use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{action_button, modal_backdrop, modal_footer, modal_header};
use crate::ui::theme;
use crate::ui::widgets::{ButtonKind, card, glyph, icon};

pub fn render_delete_confirm_modal(
    app: &RdpManagerApp,
    target_id: &str,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let name = app
        .connections
        .iter()
        .find(|c| c.id == target_id)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let delete_id = target_id.to_string();

    let header = modal_header(
        "del-close",
        Some(
            div()
                .text_color(p.danger)
                .child(icon(glyph::DELETE, 28.))
                .into_any_element(),
        ),
        "Excluir esta conexão?",
        "Esta ação não pode ser desfeita.",
        None,
        cx.listener(|this, _, _, cx| {
            this.connection_to_delete = None;
            cx.notify();
        }),
        &p,
    );
    let body = div()
        .px(px(24.))
        .child(
            card(&p)
                .px(px(16.))
                .py(px(12.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .child("O perfil e as credenciais salvas serão removidos."),
                ),
        )
        .into_any_element();
    let footer = modal_footer(
        vec![action_button(
            "del-confirm",
            ButtonKind::Danger,
            None,
            "Excluir",
            false,
            cx.listener(move |this, _, _, cx| this.execute_delete(&delete_id, cx)),
            &p,
        )],
        Some(action_button(
            "del-cancel",
            ButtonKind::Subtle,
            None,
            "Cancelar",
            false,
            cx.listener(|this, _, _, cx| {
                this.connection_to_delete = None;
                cx.notify();
            }),
            &p,
        )),
    );

    modal_backdrop(
        "delete-confirm-backdrop",
        420.,
        cx.listener(|this, _, _, cx| {
            this.connection_to_delete = None;
            cx.notify();
        }),
        header,
        None,
        body,
        footer.into_any_element(),
        &p,
    )
}

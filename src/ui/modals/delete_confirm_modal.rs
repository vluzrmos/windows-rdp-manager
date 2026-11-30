use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::ui::app::RdpManagerApp;
use crate::ui::modals::secondary_btn;
use crate::ui::theme;

pub fn render_delete_confirm_modal(
    target_id: &str,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let delete_id = target_id.to_string();

    div()
        .id("delete-confirm-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(theme::color_alpha(0x000000, 0.65))
        .flex()
        .items_center()
        .justify_center()
        .p(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.connection_to_delete = None;
            cx.notify();
        }))
        .child(
            div()
                .id("delete-confirm-box")
                .w(px(384.))
                .max_w_full()
                .bg(rgb(theme::BG_MODAL))
                .border_1()
                .border_color(theme::color_alpha(theme::BORDER_SLATE_700, 0.85))
                .rounded(px(16.))
                .shadow_lg()
                .p(px(24.))
                .flex()
                .flex_col()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.))
                        .mb(px(16.))
                        .child(
                            div()
                                .w(px(36.))
                                .h(px(36.))
                                .rounded(px(8.))
                                .bg(theme::color_alpha(theme::ROSE_500, 0.2))
                                .border_1()
                                .border_color(theme::color_alpha(theme::ROSE_500, 0.35))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Trash)
                                        .size(px(18.))
                                        .text_color(rgb(theme::ROSE_400)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(rgb(theme::TEXT_WHITE))
                                        .child("Confirmar Exclusão"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .child("Esta ação não pode ser desfeita."),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::TEXT_SLATE_300))
                        .mb(px(20.))
                        .child("Tem certeza que deseja remover este perfil de conexão e suas credenciais salvas?"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .child(secondary_btn(
                            "del-cancel",
                            "Cancelar",
                            cx.listener(|this, _, _, cx| {
                                this.connection_to_delete = None;
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .id("del-confirm")
                                .px(px(16.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(theme::ROSE_600))
                                .hover(|s| s.bg(rgb(theme::ROSE_500)))
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(rgb(theme::TEXT_WHITE))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.execute_delete(&delete_id, cx);
                                }))
                                .child("Excluir"),
                        ),
                ),
        )
        .into_any_element()
}

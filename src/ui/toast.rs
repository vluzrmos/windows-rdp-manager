use gpui_kit::{AnyElement, IntoElement, ParentElement, Styled, div, px};

use crate::ui::theme::Palette;
use crate::ui::widgets::{CARD_RADIUS, glyph, icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub text: String,
    pub kind: ToastKind,
}

pub fn render_toast(toast: &ToastMessage, p: &Palette) -> AnyElement {
    let (glyph, color) = match toast.kind {
        ToastKind::Success => (glyph::CHECK, p.success),
        ToastKind::Error => (glyph::WARNING, p.danger),
        ToastKind::Info => (glyph::INFO, p.accent),
    };

    div()
        .absolute()
        .bottom(px(24.))
        .right(px(24.))
        .max_w(px(420.))
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .rounded(px(CARD_RADIUS))
        .bg(p.flyout)
        .border_1()
        .border_color(p.stroke)
        .shadow_lg()
        .text_sm()
        .text_color(p.text)
        .child(div().text_color(color).child(icon(glyph, 16.)))
        .child(div().min_w_0().child(toast.text.clone()))
        .into_any_element()
}

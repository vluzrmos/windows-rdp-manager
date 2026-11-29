use gpui_kit::{AnyElement, IntoElement, ParentElement, Styled, div, px, rgb};

use crate::ui::theme;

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

pub fn render_toast(toast: &ToastMessage) -> AnyElement {
    let (bg, border, text_color) = match toast.kind {
        ToastKind::Success => (theme::EMERALD_950, theme::EMERALD_800, 0x6ee7b7),
        ToastKind::Error => (theme::ROSE_950, theme::ROSE_800, theme::ROSE_300),
        ToastKind::Info => (theme::BG_SLATE_900, theme::BORDER_SLATE_700, theme::TEXT_SLATE_200),
    };

    div()
        .absolute()
        .bottom(px(20.))
        .right(px(20.))
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .shadow_lg()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(text_color))
        .child(toast.text.clone())
        .into_any_element()
}

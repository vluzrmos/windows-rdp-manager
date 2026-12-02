pub mod about_modal;
pub mod connection_modal;
pub mod delete_confirm_modal;
pub mod export_import_modal;
pub mod password_modal;
pub mod settings_modal;
pub mod update_modal;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::ui::theme;

pub fn modal_backdrop(
    id: &'static str,
    width: f32,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    header: AnyElement,
    tabs: Option<AnyElement>,
    body: AnyElement,
    footer: AnyElement,
) -> AnyElement {
    div()
        .id(id)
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
        .on_click(on_close)
        .child(
            div()
                .id((id, 1usize))
                .w(px(width))
                .max_w_full()
                .max_h(px(680.))
                .bg(rgb(theme::BG_MODAL))
                .border_1()
                .border_color(theme::color_alpha(theme::BORDER_SLATE_700, 0.85))
                .rounded(px(16.))
                .shadow_lg()
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(header)
                .when_some(tabs, |el, t| el.child(t))
                .child(body)
                .child(footer),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn modal_header(
    close_id: &'static str,
    icon: IconName,
    icon_color: u32,
    icon_bg: u32,
    icon_border: u32,
    title: &'static str,
    subtitle: Option<String>,
    extra_right: Option<AnyElement>,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .px(px(24.))
        .py(px(16.))
        .border_b_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .overflow_hidden()
                .child(
                    div()
                        .w(px(32.))
                        .h(px(32.))
                        .rounded(px(8.))
                        .bg(theme::color_alpha(icon_bg, 0.2))
                        .border_1()
                        .border_color(theme::color_alpha(icon_border, 0.35))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(Icon::new(icon).size(px(16.)).text_color(rgb(icon_color))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(rgb(theme::TEXT_WHITE))
                                .child(title),
                        )
                        .when_some(subtitle, |el, sub| {
                            el.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .truncate()
                                    .child(sub),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .when_some(extra_right, |el, extra| el.child(extra))
                .child(
                    div()
                        .id(close_id)
                        .p(px(6.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .hover(|s| {
                            s.bg(rgb(theme::BG_SLATE_800))
                                .text_color(rgb(theme::TEXT_WHITE))
                        })
                        .tooltip(|window, cx| Tooltip::new("Fechar").build(window, cx))
                        .on_click(on_close)
                        .child(Icon::new(IconName::X).size(px(16.))),
                ),
        )
        .into_any_element()
}

pub fn field_label(text: impl Into<String>) -> AnyElement {
    div()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(rgb(theme::TEXT_SLATE_300))
        .mb(px(4.))
        .child(text.into())
        .into_any_element()
}

pub fn input_container(child: AnyElement) -> AnyElement {
    div()
        .w_full()
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(rgb(theme::BG_SLATE_900))
        .border_1()
        .border_color(theme::color_alpha(theme::BORDER_SLATE_700, 0.85))
        .child(child)
        .into_any_element()
}

pub fn toggle_card(
    id: impl Into<gpui_kit::ElementId>,
    checked: bool,
    disabled: bool,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id = id.into();
    let title = title.into();
    let subtitle = subtitle.into();
    let cb_id = format!("{id:?}-cb");
    let cb = Checkbox::new(cb_id)
        .w_full()
        .gap(px(12.))
        .checked(checked)
        .disabled(disabled)
        .when(!disabled, |c| c.cursor_pointer())
        .on_click(move |val, window, cx| {
            if !disabled {
                on_toggle(val, window, cx);
            }
        })
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_WHITE))
                        .child(title),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child(subtitle),
                ),
        );

    div()
        .id(id)
        .w_full()
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .when(disabled, |s| {
            s.bg(theme::color_alpha(theme::BG_SLATE_900, 0.35))
                .border_color(theme::color_alpha(theme::BORDER_SLATE_800, 0.5))
                .opacity(0.45)
        })
        .when(!disabled, |s| {
            s.bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
                .border_color(rgb(theme::BORDER_SLATE_800))
                .hover(|h| h.border_color(rgb(theme::BORDER_SLATE_700)))
        })
        .child(cb)
        .into_any_element()
}

pub fn secondary_btn(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<String>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(px(16.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(rgb(theme::BG_SLATE_800))
        .hover(|s| s.bg(rgb(theme::BG_SLATE_700)).text_color(rgb(theme::TEXT_WHITE)))
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(theme::TEXT_SLATE_300))
        .cursor_pointer()
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

pub fn primary_btn(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<String>,
    icon: Option<IconName>,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(px(16.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(rgb(theme::BLUE_600))
        .when(!disabled, |s| {
            s.cursor_pointer().hover(|h| h.bg(rgb(theme::BLUE_500)))
        })
        .when(disabled, |s| s.opacity(0.5))
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(theme::TEXT_WHITE))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .on_click(move |ev, window, cx| {
            if !disabled {
                on_click(ev, window, cx);
            }
        })
        .when_some(icon, |el, ic| el.child(Icon::new(ic).size(px(14.))))
        .child(label.into())
        .into_any_element()
}

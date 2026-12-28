pub mod about_modal;
pub mod connection_modal;
pub mod delete_confirm_modal;
pub mod export_import_modal;
pub mod password_modal;
pub mod settings_modal;
pub mod update_modal;

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Div, ElementId, Entity, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Role, SharedString, StatefulInteractiveElement,
    Styled, Toggled, Window, div, px, relative,
};

use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, CARD_RADIUS, CONTROL_HEIGHT, CONTROL_RADIUS, button, card, glyph, icon,
    icon_button, title,
};

const PADDING: f32 = 24.;

#[allow(clippy::too_many_arguments)]
pub fn modal_backdrop(
    id: &'static str,
    width: f32,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    header: AnyElement,
    tabs: Option<AnyElement>,
    body: AnyElement,
    footer: AnyElement,
    p: &Palette,
) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .bg(theme::color_alpha(0x000000, if p.dark { 0.55 } else { 0.3 }))
        .flex()
        .items_center()
        .justify_center()
        .p(px(16.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_close)
        .child(
            div()
                .id((id, 1usize))
                .w(px(width))
                .max_w_full()
                .max_h(relative(1.))
                .bg(p.dialog())
                .text_color(p.text)
                .border_1()
                .border_color(p.stroke)
                .rounded(px(8.))
                .shadow_lg()
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(header)
                .children(tabs)
                .child(body)
                .child(footer),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn modal_header(
    close_id: &'static str,
    lead: Option<AnyElement>,
    heading: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    extra_right: Option<AnyElement>,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    div()
        .px(px(PADDING))
        .pt(px(20.))
        .pb(px(16.))
        .flex()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(px(16.))
        .children(lead)
        .child(
            div().flex_1().min_w_0().child(title(heading)).child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .truncate()
                    .child(subtitle.into()),
            ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_shrink_0()
                .self_start()
                .gap(px(4.))
                .children(extra_right)
                .child(
                    icon_button(
                        close_id,
                        ButtonKind::Subtle,
                        glyph::CLOSE,
                        CONTROL_HEIGHT,
                        p,
                    )
                    .tooltip(|window, cx| Tooltip::new("Fechar").build(window, cx))
                    .on_click(on_close),
                ),
        )
        .into_any_element()
}

/// Ações à esquerda, com a principal primeiro; "Cancelar" ou "Fechar" à direita.
pub fn modal_footer(actions: Vec<AnyElement>, dismiss: Option<AnyElement>) -> Div {
    div()
        .px(px(PADDING))
        .py(px(20.))
        .flex()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(px(8.))
        .children(actions)
        .child(div().flex_1())
        .children(dismiss)
}

pub fn action_button(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    button(id, kind, glyph, label, CONTROL_HEIGHT, p)
        .when(disabled, |el| el.opacity(0.5).cursor_default())
        .on_click(move |event, window, cx| {
            if !disabled {
                on_click(event, window, cx);
            }
        })
        .into_any_element()
}

pub fn modal_tabs(tabs: Vec<AnyElement>, p: &Palette) -> AnyElement {
    div()
        .mx(px(PADDING))
        .flex()
        .flex_row()
        .flex_shrink_0()
        .gap(px(4.))
        .border_b_1()
        .border_color(p.stroke)
        .children(tabs)
        .into_any_element()
}

pub fn modal_tab(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    let p = *p;
    div()
        .id(id)
        .relative()
        .h(px(36.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded_t(px(CONTROL_RADIUS))
        .border_1()
        .border_color(p.stroke.opacity(0.))
        .text_sm()
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Tab)
        .aria_selected(active)
        .focus_visible(move |s| s.border_color(p.text))
        .map(|el| {
            if active {
                el.font_weight(FontWeight::SEMIBOLD).child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(px(11.))
                        .right(px(11.))
                        .h(px(3.))
                        .rounded(px(2.))
                        .bg(p.accent),
                )
            } else {
                el.text_color(p.muted).hover(move |s| s.text_color(p.text))
            }
        })
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

pub fn section_title(text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
        .into_any_element()
}

/// Título com os cartões que pertencem a ele.
pub fn section(text: impl Into<SharedString>, content: AnyElement) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(section_title(text))
        .child(content)
        .into_any_element()
}

pub fn field(label: impl Into<SharedString>, control: impl IntoElement, p: &Palette) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_sm().child(label.into()))
        .child(underlined(control, p))
}

/// Linha inferior mais forte, que o destaque do foco cobre.
pub fn underlined(control: impl IntoElement, p: &Palette) -> Div {
    div()
        .relative()
        .w_full()
        .min_w_0()
        .child(
            div()
                .absolute()
                .bottom_0()
                .left(px(2.))
                .right(px(2.))
                .h(px(1.))
                .bg(p.muted),
        )
        .child(control)
}

pub fn text_input(state: &Entity<InputState>, p: &Palette) -> Input {
    Input::new(state).bg(p.control)
}

/// Cartão com linhas separadas, como nas Configurações do Windows.
pub fn rows_card(rows: Vec<AnyElement>, p: &Palette) -> AnyElement {
    let stroke = p.stroke;
    card(p)
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(move |(idx, row)| {
            div()
                .w_full()
                .when(idx > 0, |el| el.border_t_1().border_color(stroke))
                .child(row)
        }))
        .into_any_element()
}

/// Linha com ícone, texto e um controle à direita.
pub fn setting_row(
    glyph: &'static str,
    heading: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    p: &Palette,
) -> Div {
    let subtitle = subtitle.into();
    div()
        .w_full()
        .min_h(px(52.))
        .px(px(16.))
        .py(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.))
        .border_1()
        .border_color(p.stroke.opacity(0.))
        .child(icon(glyph, 18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(heading.into()))
                .when(!subtitle.is_empty(), |el| {
                    el.child(div().text_xs().text_color(p.muted).child(subtitle))
                }),
        )
        .children(trailing)
}

#[allow(clippy::too_many_arguments)]
pub fn toggle_row(
    id: &'static str,
    glyph: &'static str,
    heading: &'static str,
    subtitle: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    let p = *p;
    let row = setting_row(glyph, heading, subtitle, Some(switch(checked, &p)), &p)
        .id(id)
        .role(Role::Switch)
        .aria_label(heading)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        });
    if disabled {
        return row.opacity(0.45).into_any_element();
    }
    row.rounded(px(CARD_RADIUS))
        .cursor_pointer()
        .tab_index(0)
        .hover(move |s| s.bg(p.control_hover))
        .focus_visible(move |s| s.border_color(p.text))
        .on_click(move |_, window, cx| on_toggle(&!checked, window, cx))
        .into_any_element()
}

fn switch(checked: bool, p: &Palette) -> AnyElement {
    let (fill, border, thumb) = if checked {
        (p.accent, p.accent, p.on_accent)
    } else {
        (p.control.opacity(0.), p.muted, p.muted)
    };
    div()
        .w(px(40.))
        .h(px(20.))
        .flex_shrink_0()
        .px(px(3.))
        .flex()
        .flex_row()
        .items_center()
        .when(checked, |el| el.justify_end())
        .rounded(px(10.))
        .border_1()
        .border_color(border)
        .bg(fill)
        .child(div().size(px(12.)).rounded_full().bg(thumb))
        .into_any_element()
}

/// Caixa de escolha; `on_select` recebe a posição da opção.
pub fn select(
    id: &'static str,
    width: f32,
    options: Vec<SharedString>,
    selected: usize,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    let label = options.get(selected).cloned().unwrap_or_default();
    let on_select = Rc::new(on_select);
    let trigger = Button::new(id)
        .outline()
        .dropdown_caret(true)
        .label(label)
        .w(px(width))
        .bg(p.control)
        .border_color(p.stroke)
        .text_color(p.text)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu
                .min_w(px(width))
                .max_w(px(620.))
                .max_h(px(300.))
                .scrollable(true);
            options
                .iter()
                .enumerate()
                .fold(menu, |menu, (index, option)| {
                    let on_select = on_select.clone();
                    menu.item(
                        PopupMenuItem::new(option.clone())
                            .checked(index == selected)
                            .on_click(move |_, window, cx| on_select(&index, window, cx)),
                    )
                })
        });
    div()
        .w(px(width))
        .flex_shrink_0()
        .child(underlined(trigger, p))
        .into_any_element()
}

pub fn radio_card(
    id: &'static str,
    heading: &'static str,
    subtitle: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> AnyElement {
    let p = *p;
    card(&p)
        .id(id)
        .flex_1()
        .min_w_0()
        .p(px(14.))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .cursor_pointer()
        .tab_index(0)
        .role(Role::RadioButton)
        .aria_label(heading)
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .when(active, |el| el.border_color(p.accent))
        .hover(move |s| s.bg(p.control_hover))
        .focus_visible(move |s| s.border_color(p.text))
        .on_click(on_click)
        .child(
            div()
                .size(px(20.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .map(|el| {
                    if active {
                        el.bg(p.accent)
                            .child(div().size(px(8.)).rounded_full().bg(p.on_accent))
                    } else {
                        el.border_1().border_color(p.muted)
                    }
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(heading))
                .child(div().text_xs().text_color(p.muted).child(subtitle)),
        )
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Error,
}

pub fn notice(kind: NoticeKind, text: impl Into<SharedString>, p: &Palette) -> Div {
    let (glyph, color) = match kind {
        NoticeKind::Info => (glyph::INFO, p.accent),
        NoticeKind::Success => (glyph::CHECK, p.success),
        NoticeKind::Error => (glyph::WARNING, p.danger),
    };
    card(p)
        .w_full()
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .text_sm()
        .child(div().pt(px(2.)).text_color(color).child(icon(glyph, 16.)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

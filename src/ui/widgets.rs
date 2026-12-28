//! Controles no estilo Fluent compartilhados pelas telas.

use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, div, px, relative,
};

use crate::ui::theme::{self, Palette};

pub const CARD_RADIUS: f32 = 7.;
pub const CONTROL_RADIUS: f32 = 4.;
pub const CONTROL_HEIGHT: f32 = 32.;
/// Altura dos controles dentro de linhas e cartões.
pub const COMPACT_HEIGHT: f32 = 28.;

/// Caracteres da Segoe Fluent Icons, também presentes na Segoe MDL2 Assets do Windows 10.
pub mod glyph {
    pub const ADD: &str = "\u{E710}";
    pub const BACKUP: &str = "\u{E8B5}";
    pub const CAMERA: &str = "\u{E722}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CLEAR: &str = "\u{E711}";
    pub const CLIPBOARD: &str = "\u{E77F}";
    pub const CLOCK: &str = "\u{E823}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const COLOR: &str = "\u{E790}";
    pub const COPY: &str = "\u{E8C8}";
    pub const CROP: &str = "\u{E7A8}";
    pub const DELETE: &str = "\u{E74D}";
    /// Desenho próprio, não um caractere da fonte.
    pub const DOCK: &str = crate::ui::assets::DOCK_TOP;
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const DUPLICATE: &str = "\u{F413}";
    pub const EDIT: &str = "\u{E70F}";
    pub const EXIT_FULLSCREEN: &str = "\u{E73F}";
    pub const EYE: &str = "\u{E890}";
    pub const EYE_OFF: &str = "\u{ED1A}";
    pub const FIT: &str = "\u{E9A6}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const FULLSCREEN: &str = "\u{E740}";
    pub const GRID: &str = "\u{F0E2}";
    pub const INFO: &str = "\u{E946}";
    pub const LAPTOP: &str = "\u{E770}";
    pub const LIST: &str = "\u{E8FD}";
    pub const LOCK: &str = "\u{E72E}";
    pub const MAXIMIZE: &str = "\u{E922}";
    pub const MIC: &str = "\u{E720}";
    pub const MIC_OFF: &str = "\u{F781}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const MONITOR: &str = "\u{E7F4}";
    pub const MOON: &str = "\u{E708}";
    pub const MORE: &str = "\u{E712}";
    pub const NETWORK: &str = "\u{E968}";
    pub const OPEN_WINDOW: &str = "\u{E8A7}";
    pub const PASSWORD: &str = "\u{E8D7}";
    pub const PLAY: &str = "\u{E768}";
    pub const POWER: &str = "\u{E7E8}";
    pub const PRINTER: &str = "\u{E749}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const RESTORE: &str = "\u{E923}";
    pub const SEARCH: &str = "\u{E721}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_FILLED: &str = "\u{E735}";
    pub const STOP: &str = "\u{E71A}";
    pub const SUN: &str = "\u{E706}";
    pub const SYNC: &str = "\u{E895}";
    pub const TEST: &str = "\u{E9D9}";
    pub const TIMER: &str = "\u{E916}";
    pub const UPLOAD: &str = "\u{E898}";
    pub const VIDEO: &str = "\u{E714}";
    pub const VOLUME_HIGH: &str = "\u{E995}";
    pub const VOLUME_LOW: &str = "\u{E993}";
    pub const VOLUME_MUTED: &str = "\u{E74F}";
    pub const WARNING: &str = "\u{E7BA}";
}

/// Ícone na cor do texto ao redor, para acompanhar os estados do controle.
pub fn icon(glyph: &'static str, size: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .font_family(theme::icon_font())
        .font_weight(FontWeight::NORMAL)
        .text_size(px(size))
        .line_height(relative(1.))
        .map(|el| {
            if glyph.ends_with(".svg") {
                el.child(Icon::empty().path(glyph).size(px(size)))
            } else {
                el.child(glyph)
            }
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Ação principal: no máximo uma por tela.
    Accent,
    /// Ação que se repete em cada item: entre a principal e a neutra.
    Tonal,
    Standard,
    /// Sem moldura até o mouse passar.
    Subtle,
    /// Confirmação de uma ação destrutiva.
    Danger,
}

/// Aparência e estados comuns a todo controle clicável, inclusive o foco pelo teclado.
pub fn control(id: impl Into<ElementId>, kind: ButtonKind, p: &Palette) -> Stateful<Div> {
    let p = *p;
    let (fill, hover, pressed, border, color) = match kind {
        ButtonKind::Accent => (
            p.accent,
            p.accent.opacity(0.9),
            p.accent.opacity(0.8),
            p.accent.opacity(0.),
            p.on_accent,
        ),
        ButtonKind::Tonal => {
            // Mais opaco que isto, o texto perde contraste com o fundo.
            let (fill, hover, pressed) = if p.dark {
                (0.16, 0.20, 0.10)
            } else {
                (0.10, 0.15, 0.06)
            };
            (
                p.accent.opacity(fill),
                p.accent.opacity(hover),
                p.accent.opacity(pressed),
                p.accent.opacity(0.38),
                p.accent,
            )
        }
        ButtonKind::Standard => (
            p.control,
            p.control_hover,
            p.control_pressed,
            p.stroke,
            p.text,
        ),
        ButtonKind::Subtle => (
            p.control.opacity(0.),
            p.control_hover,
            p.control_pressed,
            p.stroke.opacity(0.),
            p.text,
        ),
        ButtonKind::Danger => {
            let fill = theme::color_alpha(theme::DANGER_FILL, 1.);
            let white = theme::color_alpha(0xffffff, 1.);
            (
                fill,
                fill.opacity(0.9),
                fill.opacity(0.8),
                fill.opacity(0.),
                white,
            )
        }
    };
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(border)
        .bg(fill)
        .text_color(color)
        .cursor_pointer()
        .tab_index(0)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .focus_visible(move |s| s.border_color(p.text))
}

pub fn button(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    height: f32,
    p: &Palette,
) -> Stateful<Div> {
    control(id, kind, p)
        .h(px(height))
        .px(px(12.))
        .gap(px(8.))
        .text_sm()
        .whitespace_nowrap()
        .when(
            matches!(kind, ButtonKind::Accent | ButtonKind::Danger),
            |el| el.font_weight(FontWeight::SEMIBOLD),
        )
        .when_some(glyph, |el, glyph| el.child(icon(glyph, 14.)))
        .child(label.into())
}

pub fn icon_button(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    glyph: &'static str,
    size: f32,
    p: &Palette,
) -> Stateful<Div> {
    control(id, kind, p).size(px(size)).child(icon(glyph, 14.))
}

/// Moldura de um grupo de botões em que só um fica selecionado.
pub fn segmented(p: &Palette) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .bg(p.control)
        .border_1()
        .border_color(p.stroke)
}

pub fn card(p: &Palette) -> Div {
    div()
        .bg(p.card)
        .border_1()
        .border_color(p.stroke)
        .rounded(px(CARD_RADIUS))
}

/// Título de página ou diálogo.
pub fn title(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(theme::display_font())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(20.))
        .line_height(px(28.))
        .child(text.into())
}

/// Ponto colorido com texto: o estado nunca depende só da cor.
pub fn status(color: Hsla, label: impl Into<SharedString>) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(px(7.))
        .text_xs()
        .child(div().size(px(8.)).rounded_full().bg(color).flex_shrink_0())
        .child(label.into())
        .into_any_element()
}

pub fn badge(label: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex_shrink_0()
        .px(px(7.))
        .rounded(px(CONTROL_RADIUS))
        .bg(p.control)
        .border_1()
        .border_color(p.stroke)
        .text_xs()
        .child(label.into())
}

/// Combinação desenhada como teclas.
pub fn key_caps(keys: &[&'static str], p: &Palette) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .gap(px(4.))
        .children(keys.iter().map(|key| {
            div()
                .h(px(20.))
                .min_w(px(20.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(CONTROL_RADIUS))
                .bg(p.key)
                .border_1()
                .border_b_2()
                .border_color(p.key_edge)
                .text_size(px(11.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(*key)
        }))
        .into_any_element()
}

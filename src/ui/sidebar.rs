use std::collections::BTreeMap;

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, FontWeight, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::models::ThemePreference;
use crate::ui::app::{GROUP_ALL, GROUP_FAVORITES, RdpManagerApp};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, COMPACT_HEIGHT, CONTROL_HEIGHT, control, glyph, icon, icon_button, segmented,
};

pub const SIDEBAR_WIDTH: f32 = 256.;
const ITEM_HEIGHT: f32 = 36.;

pub fn render_sidebar(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let p = theme::palette(cx);
    let favorite_count = app.connections.iter().filter(|c| c.is_favorite).count();
    let mut groups = BTreeMap::<&str, usize>::new();
    for conn in &app.connections {
        *groups.entry(conn.effective_group()).or_default() += 1;
    }
    let has_groups = !groups.is_empty();

    let group_items: Vec<AnyElement> = groups
        .into_iter()
        .enumerate()
        .map(|(idx, (group, count))| {
            filter_item(
                ("sidebar-group", idx),
                glyph::FOLDER,
                group.to_string(),
                group.to_string(),
                count,
                app,
                &p,
                cx,
            )
        })
        .collect();

    div()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .px(px(8.))
                .pt(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(filter_item(
                    "nav-all",
                    glyph::MONITOR,
                    "Todas as conexões",
                    GROUP_ALL.to_string(),
                    app.connections.len(),
                    app,
                    &p,
                    cx,
                ))
                .child(filter_item(
                    "nav-favorites",
                    glyph::STAR,
                    "Favoritos",
                    GROUP_FAVORITES.to_string(),
                    favorite_count,
                    app,
                    &p,
                    cx,
                ))
                .child(
                    div()
                        .mt(px(14.))
                        .pl(px(12.))
                        .pr(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Grupos"),
                        )
                        .child(
                            icon_button(
                                "sidebar-add-group",
                                ButtonKind::Subtle,
                                glyph::ADD,
                                COMPACT_HEIGHT,
                                &p,
                            )
                            .tooltip(|window, cx| Tooltip::new("Nova conexão").build(window, cx))
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.open_new_connection_modal(window, cx);
                                },
                            )),
                        ),
                )
                .children(group_items)
                .when(!has_groups, |el| {
                    el.child(
                        div()
                            .px(px(12.))
                            .text_xs()
                            .text_color(p.muted)
                            .child("Nenhum grupo cadastrado"),
                    )
                }),
        )
        .child(
            div()
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(nav_item(
                    "sidebar-export-import",
                    glyph::BACKUP,
                    "Backup e exportação",
                    None,
                    false,
                    &p,
                    cx.listener(|this, _, window, cx| this.open_export_import_modal(window, cx)),
                ))
                .child(nav_item(
                    "sidebar-settings",
                    glyph::SETTINGS,
                    "Configurações",
                    None,
                    false,
                    &p,
                    cx.listener(|this, _, window, cx| this.open_settings_modal(window, cx)),
                ))
                .child(nav_item(
                    "sidebar-about",
                    glyph::INFO,
                    "Sobre",
                    None,
                    false,
                    &p,
                    cx.listener(|this, _, _, cx| this.open_about_modal(cx)),
                ))
                .child(render_theme_switch(app, &p, cx)),
        )
        .into_any_element()
}

fn render_theme_switch(
    app: &RdpManagerApp,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let option = |id: &'static str, glyph: &'static str, label: &'static str, theme| {
        let selected = app.settings.theme == theme;
        control(id, ButtonKind::Subtle, p)
            .flex_1()
            .h(px(CONTROL_HEIGHT - 2.))
            .gap(px(6.))
            .text_xs()
            .when(selected, |el| el.bg(p.control_hover))
            .on_click(cx.listener(move |this, _, _, cx| this.set_theme(theme, cx)))
            .child(icon(glyph, 14.).when(selected, |el| el.text_color(p.accent)))
            .child(label)
    };
    segmented(p)
        .mt(px(4.))
        .child(option(
            "theme-light",
            glyph::SUN,
            "Claro",
            ThemePreference::Light,
        ))
        .child(option(
            "theme-dark",
            glyph::MOON,
            "Escuro",
            ThemePreference::Dark,
        ))
        .child(option(
            "theme-system",
            glyph::LAPTOP,
            "Sistema",
            ThemePreference::System,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn filter_item(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
    group: String,
    count: usize,
    app: &RdpManagerApp,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let active = app.selected_group == group;
    nav_item(
        id,
        glyph,
        label,
        Some(count),
        active,
        p,
        cx.listener(move |this, _, _, cx| {
            this.selected_group = group.clone();
            cx.notify();
        }),
    )
}

fn nav_item(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
    count: Option<usize>,
    active: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    control(id, ButtonKind::Subtle, p)
        .relative()
        .w_full()
        .h(px(ITEM_HEIGHT))
        .px(px(12.))
        .gap(px(12.))
        .justify_start()
        .text_sm()
        .when(active, |el| {
            el.bg(p.control_hover).child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((ITEM_HEIGHT - 2. - 16.) / 2.))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded(px(2.))
                    .bg(p.accent),
            )
        })
        .on_click(on_click)
        .child(icon(glyph, 16.))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when_some(count, |el, count| {
            el.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(p.muted)
                    .child(count.to_string()),
            )
        })
        .into_any_element()
}

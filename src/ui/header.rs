use std::collections::BTreeSet;

use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, ElementId, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::ui::app::{GROUP_ALL, GROUP_FAVORITES, RdpManagerApp, ViewMode};
use crate::ui::sidebar::SIDEBAR_WIDTH;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, CONTROL_RADIUS, button, control, glyph, icon, icon_button,
    key_caps, title,
};

pub const CONTENT_PADDING: f32 = 24.;
/// Etiquetas mostradas antes do botão "+N".
const COLLAPSED_TAGS: usize = 8;

/// Largura útil da área de conexões.
pub fn content_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - 2. * CONTENT_PADDING
}

pub fn render_header(
    app: &RdpManagerApp,
    window: &Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    // Em janelas estreitas a busca ganha uma linha própria, em vez de espremer o título.
    let stacked = content_width(window) < 860.;
    let heading = match app.selected_group.as_str() {
        GROUP_ALL => "Todas as conexões".to_string(),
        GROUP_FAVORITES => "Favoritos".to_string(),
        group => group.to_string(),
    };

    div()
        .w_full()
        .flex_shrink_0()
        .px(px(CONTENT_PADDING))
        .pt(px(12.))
        .pb(px(16.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(title(heading).truncate())
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .truncate()
                                .child(summary(app)),
                        ),
                )
                .when(!stacked, |el| {
                    el.child(div().w(px(300.)).child(render_search(app, &p, cx)))
                })
                .when(!app.settings.disable_ping_status, |el| {
                    let checking = app.is_checking_ping;
                    el.child(
                        icon_button(
                            "refresh-ping-btn",
                            ButtonKind::Standard,
                            glyph::REFRESH,
                            CONTROL_HEIGHT,
                            &p,
                        )
                        .when(checking, |s| s.text_color(p.accent))
                        .tooltip(move |window, cx| {
                            Tooltip::new(if checking {
                                "Verificando status..."
                            } else {
                                "Atualizar status (F5)"
                            })
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.is_checking_ping {
                                this.trigger_batch_ping(cx);
                            }
                        })),
                    )
                })
                .child({
                    let docked = app.settings.always_dock_connections;
                    icon_button(
                        "dock-mode-btn",
                        ButtonKind::Standard,
                        glyph::DOCK,
                        CONTROL_HEIGHT,
                        &p,
                    )
                    .when(docked, |s| s.border_color(p.accent).text_color(p.accent))
                    .tooltip(move |window, cx| {
                        Tooltip::new(if docked {
                            "Modo encaixado ativo: toda nova conexão abre em aba"
                        } else {
                            "Modo encaixado: abrir toda nova conexão em aba"
                        })
                        .build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_always_dock_connections(cx);
                    }))
                })
                .child(render_view_switch(app, &p, cx))
                .child(
                    button(
                        "new-connection-btn",
                        ButtonKind::Accent,
                        Some(glyph::ADD),
                        "Nova conexão",
                        CONTROL_HEIGHT,
                        &p,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_new_connection_modal(window, cx);
                    })),
                ),
        )
        .when(stacked, |el| el.child(render_search(app, &p, cx)))
        .children(render_tags(app, &p, cx))
        .into_any_element()
}

fn summary(app: &RdpManagerApp) -> String {
    if app.settings.disable_ping_status {
        let count = app.connections.len();
        return if count == 1 {
            "1 conexão".to_string()
        } else {
            format!("{count} conexões")
        };
    }
    let (mut online, mut offline) = (0usize, 0usize);
    for conn in app.connections.iter().filter(|c| !c.is_inactive) {
        match app.ping_result(conn) {
            Some(ping) if ping.online => online += 1,
            Some(_) => offline += 1,
            None => {}
        }
    }
    format!("{online} online · {offline} offline")
}

fn render_search(app: &RdpManagerApp, p: &Palette, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    div()
        .w_full()
        .h(px(CONTROL_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .pl(px(10.))
        .pr(px(6.))
        .rounded(px(CONTROL_RADIUS))
        .bg(p.control)
        .border_1()
        .border_color(p.stroke)
        .child(div().text_color(p.muted).child(icon(glyph::SEARCH, 14.)))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&app.search_input)
                    .appearance(false)
                    .bordered(false),
            ),
        )
        .child(if app.search_query.is_empty() {
            key_caps(&["Ctrl", "K"], p)
        } else {
            icon_button("clear-search", ButtonKind::Subtle, glyph::CLEAR, 22., p)
                .tooltip(|window, cx| Tooltip::new("Limpar busca").build(window, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.search_query.clear();
                    this.search_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    cx.notify();
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn render_view_switch(
    app: &RdpManagerApp,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let option = |id: &'static str, glyph: &'static str, tooltip: &'static str, mode: ViewMode| {
        icon_button(id, ButtonKind::Subtle, glyph, CONTROL_HEIGHT - 2., p)
            .when(app.view_mode == mode, |s| {
                s.bg(p.control_hover).text_color(p.accent)
            })
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.view_mode = mode;
                cx.notify();
            }))
    };

    div()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .bg(p.control)
        .border_1()
        .border_color(p.stroke)
        .child(option(
            "view-grid-btn",
            glyph::GRID,
            "Visualização em grade",
            ViewMode::Grid,
        ))
        .child(option(
            "view-list-btn",
            glyph::LIST,
            "Visualização em lista",
            ViewMode::List,
        ))
        .into_any_element()
}

fn render_tags(
    app: &RdpManagerApp,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> Option<AnyElement> {
    let mut tags: Vec<String> = app
        .connections
        .iter()
        .flat_map(|c| c.tags.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if tags.is_empty() {
        return None;
    }

    let mut hidden = 0;
    if !app.show_all_tags && tags.len() > COLLAPSED_TAGS + 1 {
        // A etiqueta selecionada nunca fica escondida no "+N".
        let selected = app
            .selected_tag
            .as_ref()
            .and_then(|tag| tags.iter().position(|t| t == tag));
        if let Some(position) = selected
            && position >= COLLAPSED_TAGS
        {
            tags.swap(COLLAPSED_TAGS - 1, position);
        }
        hidden = tags.len() - COLLAPSED_TAGS;
        tags.truncate(COLLAPSED_TAGS);
    }

    let chips: Vec<AnyElement> = tags
        .into_iter()
        .enumerate()
        .map(|(idx, tag)| {
            let active = app.selected_tag.as_deref() == Some(tag.as_str());
            tag_chip(("header-tag", idx), tag.clone(), active, p)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_tag(&tag);
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();

    Some(
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.))
            .child(
                tag_chip("clear-tag", "Todas as tags", app.selected_tag.is_none(), p).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.selected_tag = None;
                        cx.notify();
                    }),
                ),
            )
            .children(chips)
            .when(hidden > 0, |el| {
                el.child(
                    tag_chip("more-tags", format!("+{hidden}"), false, p)
                        .tooltip(|window, cx| {
                            Tooltip::new("Mostrar todas as tags").build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_all_tags = true;
                            cx.notify();
                        })),
                )
            })
            .into_any_element(),
    )
}

fn tag_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    p: &Palette,
) -> Stateful<Div> {
    let kind = if active {
        ButtonKind::Accent
    } else {
        ButtonKind::Standard
    };
    control(id, kind, p)
        .h(px(26.))
        .max_w(px(220.))
        .px(px(12.))
        .rounded(px(13.))
        .text_xs()
        .child(div().truncate().child(label.into()))
}

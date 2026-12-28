use chrono::{DateTime, Local};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::models::{DEFAULT_RDP_PORT, RdpConnection};
use crate::ui::app::{GROUP_ALL, GROUP_FAVORITES, RdpManagerApp};
use crate::ui::connection_menu::{is_menu_open, render_connection_menu};
use crate::ui::header::content_width;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, COMPACT_HEIGHT, CONTROL_HEIGHT, badge, button, card, glyph, icon, icon_button,
    status,
};

const CARD_MIN_WIDTH: f32 = 250.;
const CARD_GAP: f32 = 12.;

pub fn filter_and_sort_connections<'a>(
    connections: &'a [RdpConnection],
    selected_group: &str,
    selected_tag: Option<&str>,
    search_query: &str,
) -> Vec<&'a RdpConnection> {
    let q = search_query.trim().to_lowercase();
    let mut result: Vec<&'a RdpConnection> = connections
        .iter()
        .filter(|conn| {
            if selected_group == GROUP_FAVORITES {
                if !conn.is_favorite {
                    return false;
                }
            } else if selected_group != GROUP_ALL && conn.effective_group() != selected_group {
                return false;
            }

            if let Some(tag) = selected_tag
                && !conn.tags.iter().any(|t| t == tag)
            {
                return false;
            }

            if !q.is_empty() {
                let match_name = conn.name.to_lowercase().contains(&q);
                let match_host = conn.host.to_lowercase().contains(&q);
                let match_user = conn.username.to_lowercase().contains(&q);
                let match_group = conn.effective_group().to_lowercase().contains(&q);
                let match_notes = conn
                    .notes
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase().contains(&q));
                let match_tags = conn.tags.iter().any(|t| t.to_lowercase().contains(&q));
                if !(match_name
                    || match_host
                    || match_user
                    || match_group
                    || match_notes
                    || match_tags)
                {
                    return false;
                }
            }

            true
        })
        .collect();

    result.sort_by(|a, b| {
        a.is_inactive
            .cmp(&b.is_inactive)
            .then_with(|| b.is_favorite.cmp(&a.is_favorite))
            .then_with(|| compare_natural_ci(&a.name, &b.name))
    });
    result
}

fn compare_natural_ci(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ca), Some(&cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = take_digits(&mut ia);
                let nb = take_digits(&mut ib);
                let ord = na.cmp(&nb);
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), Some(_)) => {
                let ca = ia.next().unwrap().to_lowercase().next().unwrap_or('\0');
                let cb = ib.next().unwrap().to_lowercase().next().unwrap_or('\0');
                if ca != cb {
                    return ca.cmp(&cb);
                }
            }
        }
    }
}

fn take_digits(iter: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut n = 0u64;
    while let Some(&c) = iter.peek() {
        if let Some(d) = c.to_digit(10) {
            n = n.saturating_mul(10).saturating_add(d as u64);
            iter.next();
        } else {
            break;
        }
    }
    n
}

pub fn format_timestamp_pt_br(ms: u64) -> String {
    let Some(utc) = DateTime::from_timestamp_millis(ms as i64) else {
        return "—".to_string();
    };
    let local: DateTime<Local> = utc.into();
    local.format("%d/%m %H:%M").to_string()
}

pub fn host_label(conn: &RdpConnection) -> String {
    if conn.effective_port() == DEFAULT_RDP_PORT {
        conn.host.clone()
    } else {
        conn.address_with_port()
    }
}

pub fn user_label(conn: &RdpConnection) -> String {
    if conn.username.is_empty() {
        return "Sem usuário definido".to_string();
    }
    match conn.domain.as_deref().filter(|d| !d.is_empty()) {
        Some(domain) => format!("{domain}\\{}", conn.username),
        None => conn.username.clone(),
    }
}

pub fn render_status(app: &RdpManagerApp, conn: &RdpConnection, p: &Palette) -> AnyElement {
    if conn.is_inactive {
        return div()
            .flex()
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .text_color(p.disabled)
            .child(icon(glyph::POWER, 12.))
            .child("Inativa")
            .into_any_element();
    }
    match app.ping_result(conn) {
        Some(ping) if ping.online => {
            status(p.success, format!("{} ms", ping.latency_ms.unwrap_or(0)))
        }
        Some(_) => status(p.danger, "Offline"),
        None => status(p.muted, "Sem dados"),
    }
}

pub fn favorite_button(
    conn: &RdpConnection,
    idx: usize,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let favorite = conn.is_favorite;
    let target = conn.clone();
    let (glyph, color) = if favorite {
        (glyph::STAR_FILLED, p.star)
    } else {
        (glyph::STAR, p.muted)
    };
    icon_button(
        ("conn-fav", idx),
        ButtonKind::Subtle,
        glyph,
        COMPACT_HEIGHT,
        p,
    )
    .text_color(color)
    .tooltip(move |window, cx| {
        Tooltip::new(if favorite {
            "Remover dos favoritos"
        } else {
            "Adicionar aos favoritos"
        })
        .build(window, cx)
    })
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_click(cx.listener(move |this, _, _, cx| {
        cx.stop_propagation();
        this.close_card_menu();
        this.toggle_favorite(&target, cx);
    }))
    .into_any_element()
}

/// "Conectar" ou, se a conexão estiver inativa, "Reativar".
pub fn main_action_button(
    app: &RdpManagerApp,
    conn: &RdpConnection,
    idx: usize,
    compact: bool,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let target = conn.clone();
    let inactive = conn.is_inactive;
    let (kind, glyph) = if inactive {
        (ButtonKind::Standard, glyph::POWER)
    } else {
        (ButtonKind::Tonal, glyph::PLAY)
    };
    let label = if inactive {
        "Reativar"
    } else if app.connecting_ids.contains(&conn.id) {
        "Iniciando..."
    } else if app.sessions.contains_key(&conn.id) {
        "Focar"
    } else {
        "Conectar"
    };
    let id_and_index = ("conn-connect", idx);
    let element = if compact {
        icon_button(id_and_index, kind, glyph, COMPACT_HEIGHT, p)
            .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
    } else {
        button(id_and_index, kind, Some(glyph), label, COMPACT_HEIGHT, p)
    };
    element
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            // Reativar reordena a lista: o segundo clique acertaria outra conexão.
            if event.click_count() > 1 {
                return;
            }
            this.close_card_menu();
            if inactive {
                this.toggle_inactive(&target, cx);
            } else {
                this.connect_by_id(&target.id, window, cx);
            }
        }))
        .into_any_element()
}

pub fn render_empty_state(has_filters: bool, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let p = theme::palette(cx);
    let (heading, hint) = if has_filters {
        (
            "Nenhuma conexão encontrada",
            "Nenhum resultado corresponde aos filtros selecionados.",
        )
    } else {
        (
            "Nenhuma conexão cadastrada",
            "Crie seu primeiro servidor para conectar em um clique.",
        )
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .p(px(32.))
        .child(
            div()
                .mb(px(12.))
                .text_color(p.muted)
                .child(icon(glyph::MONITOR, 40.)),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading),
        )
        .child(div().text_xs().text_color(p.muted).child(hint))
        .when(!has_filters, |el| {
            el.child(
                button(
                    "empty-add-conn-btn",
                    ButtonKind::Standard,
                    Some(glyph::ADD),
                    "Adicionar conexão",
                    CONTROL_HEIGHT,
                    &p,
                )
                .mt(px(16.))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_new_connection_modal(window, cx);
                })),
            )
        })
        .into_any_element()
}

pub fn render_connection_grid(
    app: &RdpManagerApp,
    filtered: &[&RdpConnection],
    window: &Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let columns = ((content_width(window) + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor();
    let columns = columns.clamp(1., 6.) as u16;

    div()
        .w_full()
        .grid()
        .grid_cols(columns)
        .gap(px(CARD_GAP))
        .children(
            filtered
                .iter()
                .enumerate()
                .map(|(idx, conn)| render_card(app, conn, idx, cx)),
        )
        .into_any_element()
}

fn render_card(
    app: &RdpManagerApp,
    conn: &RdpConnection,
    idx: usize,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let connect_id = conn.id.clone();
    let inactive = conn.is_inactive;
    let show_status = inactive || !app.settings.disable_ping_status;
    let features = [
        (conn.display.use_multimon, "Vários monitores"),
        (conn.resources.redirect_drives, "Unidades"),
        (conn.experience.admin_console, "Admin"),
    ];
    let has_details = features.iter().any(|(on, _)| *on) || !conn.tags.is_empty();
    let muted = if inactive { p.disabled } else { p.muted };
    let border = if is_menu_open(app, conn) {
        p.muted
    } else if inactive {
        p.disabled.opacity(0.5)
    } else {
        p.stroke
    };

    card(&p)
        .id(("conn-card", idx))
        .border_color(border)
        .when(inactive, |el| {
            el.bg(p.card.opacity(0.))
                .border_dashed()
                .text_color(p.disabled)
        })
        .hover(move |s| s.border_color(p.muted))
        .px(px(14.))
        .pt(px(8.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(10.))
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if !inactive && event.click_count() == 2 {
                this.connect_by_id(&connect_id, window, cx);
            }
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(COMPACT_HEIGHT))
                        .mr(px(-6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_xs()
                        .when(show_status, |el| {
                            el.child(render_status(app, conn, &p))
                                .child(div().text_color(muted).child("·"))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(muted)
                                .truncate()
                                .child(conn.effective_group().to_string()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_shrink_0()
                                .child(favorite_button(conn, idx, &p, cx))
                                .child(render_connection_menu(app, conn, idx, cx)),
                        ),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(conn.name.clone()),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_xs()
                        .text_color(muted)
                        .child(div().truncate().child(host_label(conn)))
                        .child(div().truncate().child(user_label(conn))),
                )
                .when(has_details, |el| {
                    el.child(
                        div()
                            .mt(px(10.))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .children(features.into_iter().filter(|(on, _)| *on).map(
                                |(_, label)| {
                                    badge(label, &p)
                                        .when(inactive, |el| el.bg(p.control.opacity(0.)))
                                },
                            ))
                            .children(render_card_tags(app, conn, idx, &p, cx)),
                    )
                }),
        )
        .child(
            div()
                .min_h(px(COMPACT_HEIGHT))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .text_color(muted)
                        .truncate()
                        .child(
                            conn.last_connected_at.map_or_else(
                                || "Nunca conectado".to_string(),
                                format_timestamp_pt_br,
                            ),
                        ),
                )
                .child(main_action_button(app, conn, idx, false, &p, cx)),
        )
        .into_any_element()
}

fn render_card_tags(
    app: &RdpManagerApp,
    conn: &RdpConnection,
    idx: usize,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> Vec<AnyElement> {
    let p = *p;
    let color = if conn.is_inactive {
        p.disabled
    } else {
        p.muted
    };
    conn.tags
        .iter()
        .enumerate()
        .map(|(tag_idx, tag)| {
            let selected = app.selected_tag.as_deref() == Some(tag.as_str());
            let target = tag.clone();
            div()
                .id(("card-tag", idx * 1000 + tag_idx))
                .max_w_full()
                .text_xs()
                .text_color(if selected { p.accent } else { color })
                .truncate()
                .cursor_pointer()
                .hover(move |s| s.text_color(p.text))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_tag(&target);
                    cx.notify();
                }))
                .child(format!("#{tag}"))
                .into_any_element()
        })
        .collect()
}

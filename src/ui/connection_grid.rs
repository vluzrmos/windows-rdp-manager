use chrono::{DateTime, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, deferred, div, px, rgb,
};

use crate::models::{DEFAULT_RDP_PORT, PingResult, RdpConnection};
use crate::ui::app::{GROUP_ALL, GROUP_FAVORITES, RdpManagerApp};
use crate::ui::theme;
use crate::ui::toast::ToastKind;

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

pub fn render_empty_state(
    has_filters: bool,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(px(32.))
        .child(
            div()
                .w(px(56.))
                .h(px(56.))
                .rounded(px(16.))
                .bg(rgb(theme::BG_SLATE_900))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .items_center()
                .justify_center()
                .mb(px(16.))
                .child(
                    Icon::new(IconName::Server)
                        .size(px(28.))
                        .text_color(rgb(theme::TEXT_SLATE_500)),
                ),
        )
        .child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_SLATE_200))
                .child("Nenhuma conexão encontrada"),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::TEXT_SLATE_400))
                .mt(px(4.))
                .max_w(px(380.))
                .text_center()
                .child(if has_filters {
                    "Nenhum resultado corresponde aos filtros selecionados."
                } else {
                    "Você ainda não possui perfis RDP cadastrados. Crie seu primeiro servidor para conectar em 1 clique."
                }),
        )
        .child(
            div()
                .id("empty-add-conn-btn")
                .mt(px(16.))
                .px(px(16.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(rgb(theme::BLUE_600))
                .hover(|s| s.bg(rgb(theme::BLUE_500)))
                .text_color(rgb(theme::TEXT_WHITE))
                .text_xs()
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_new_connection_modal(window, cx);
                }))
                .child(Icon::new(IconName::Plus).size(px(15.)))
                .child("Adicionar Conexão"),
        )
        .into_any_element()
}

pub fn render_connection_grid(
    app: &RdpManagerApp,
    filtered: &[&RdpConnection],
    window: &Window,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let avail_w = window.viewport_size().width - px(256. + 48.);
    let cols = if avail_w >= px(1080.) {
        4
    } else if avail_w >= px(760.) {
        3
    } else if avail_w >= px(480.) {
        2
    } else {
        1
    };

    div()
        .w_full()
        .grid()
        .grid_cols(cols)
        .gap(px(16.))
        .children(filtered.iter().enumerate().map(|(idx, conn)| {
            let key = format!("{}:{}", conn.host, conn.effective_port());
            let ping = app.ping_results.get(&key);
            render_card(app, conn, ping, idx, cx)
        }))
        .into_any_element()
}

fn render_card(
    app: &RdpManagerApp,
    conn: &RdpConnection,
    ping: Option<&PingResult>,
    idx: usize,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let conn_id_dbl = conn.id.clone();
    let conn_id_connect = conn.id.clone();
    let conn_fav = conn.clone();
    let conn_inactive = conn.clone();
    let conn_edit = conn.clone();
    let conn_dup = conn.clone();
    let conn_pwd = conn.clone();
    let conn_del_id = conn.id.clone();
    let conn_menu_id = conn.id.clone();
    let conn_menu_hover_id = conn.id.clone();
    let address_copy = conn.address_with_port();
    let has_password = conn.has_password.unwrap_or(false);
    let is_inactive = conn.is_inactive;
    let menu_open =
        !app.has_open_modal() && app.open_card_menu_id.as_deref() == Some(conn.id.as_str());
    let menu_hovered =
        menu_open && app.hovered_card_menu_id.as_deref() == Some(conn.id.as_str());
    let is_connecting = app.connecting_ids.contains(&conn.id);
    let is_session_open = app.sessions.contains_key(&conn.id);

    div()
        .id(("conn-card", idx))
        .relative()
        .bg(if is_inactive {
            if menu_hovered {
                rgb(theme::BG_CARD_INACTIVE_HOVER).into()
            } else {
                theme::color_alpha(theme::BG_CARD_INACTIVE, 0.94)
            }
        } else if menu_hovered {
            rgb(theme::BG_CARD_HOVER).into()
        } else {
            theme::color_alpha(theme::BG_CARD, 0.92)
        })
        .hover(move |s| {
            if is_inactive {
                s.bg(rgb(theme::BG_CARD_INACTIVE_HOVER))
                    .border_color(theme::color_alpha(theme::INACTIVE_PILL_BORDER, 0.9))
            } else {
                s.bg(rgb(theme::BG_CARD_HOVER))
                    .border_color(theme::color_alpha(theme::BLUE_500, 0.55))
            }
        })
        .border_1()
        .border_color(if is_inactive {
            if menu_hovered {
                theme::color_alpha(theme::INACTIVE_PILL_BORDER, 0.9)
            } else {
                theme::color_alpha(theme::BORDER_INACTIVE, 0.85)
            }
        } else if menu_hovered {
            theme::color_alpha(theme::BLUE_500, 0.55)
        } else {
            theme::color_alpha(theme::BORDER_SLATE_800, 0.85)
        })
        .rounded(px(12.))
        .p(px(16.))
        .flex()
        .flex_col()
        .justify_between()
        .when(!is_inactive, |el| el.cursor_pointer())
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if this.open_card_menu_id.is_some() {
                this.close_card_menu();
                cx.notify();
            }
            if !is_inactive && event.click_count() == 2 {
                this.connect_by_id(&conn_id_dbl, window, cx);
            }
        }))
        // Top Section
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    // Top Row: Group, Ping, Star, More Menu
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .mb(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(theme::color_alpha(
                                            if is_inactive {
                                                theme::INACTIVE_PILL_BG
                                            } else {
                                                theme::BG_SLATE_800
                                            },
                                            0.85,
                                        ))
                                        .border_1()
                                        .border_color(theme::color_alpha(
                                            if is_inactive {
                                                theme::INACTIVE_PILL_BORDER
                                            } else {
                                                theme::BORDER_SLATE_700
                                            },
                                            0.55,
                                        ))
                                        .text_size(px(10.))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(rgb(if is_inactive {
                                            theme::INACTIVE_TEXT
                                        } else {
                                            theme::TEXT_SLATE_300
                                        }))
                                        .truncate()
                                        .child(conn.effective_group().to_string()),
                                )
                                .when(is_inactive, |el| el.child(render_inactive_pill()))
                                .when(!is_inactive && !app.settings.disable_ping_status, |el| {
                                    el.when_some(ping, |d, p| d.child(render_ping_pill(p, false)))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .child({
                                    let is_fav = conn.is_favorite;
                                    div()
                                        .id(("card-fav", idx))
                                        .p(px(4.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .text_color(rgb(if is_fav {
                                            theme::AMBER_400
                                        } else {
                                            theme::TEXT_SLATE_500
                                        }))
                                        .hover(|s| s.text_color(rgb(theme::AMBER_300)))
                                        .tooltip(move |window, cx| {
                                            Tooltip::new(if is_fav {
                                                "Remover dos favoritos"
                                            } else {
                                                "Adicionar aos favoritos"
                                            })
                                            .build(window, cx)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_favorite(&conn_fav, cx);
                                        }))
                                        .child(Icon::new(IconName::Star).size(px(15.)))
                                })
                                .child(
                                    div()
                                        .id(("card-menu-btn", idx))
                                        .p(px(4.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .hover(|s| {
                                            s.bg(rgb(theme::BG_SLATE_800))
                                                .text_color(rgb(theme::TEXT_WHITE))
                                        })
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Mais ações").build(window, cx)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if this.open_card_menu_id.as_deref()
                                                == Some(conn_menu_id.as_str())
                                            {
                                                this.close_card_menu();
                                            } else {
                                                this.open_card_menu_id = Some(conn_menu_id.clone());
                                                this.hovered_card_menu_id = None;
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            Icon::new(IconName::EllipsisVertical).size(px(15.)),
                                        ),
                                ),
                        ),
                )
                // Name & Host Info
                .child(
                    div()
                        .mb(px(12.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(if is_inactive {
                                    theme::TEXT_SLATE_300
                                } else {
                                    theme::TEXT_WHITE
                                }))
                                .truncate()
                                .child(conn.name.clone()),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_xs()
                                .text_color(rgb(if is_inactive {
                                    theme::TEXT_SLATE_500
                                } else {
                                    theme::TEXT_SLATE_400
                                }))
                                .flex()
                                .flex_row()
                                .items_center()
                                .truncate()
                                .child(conn.host.clone())
                                .when(conn.effective_port() != DEFAULT_RDP_PORT, |el| {
                                    el.child(
                                        div()
                                            .text_color(rgb(theme::TEXT_SLATE_500))
                                            .child(format!(":{}", conn.effective_port())),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(11.))
                                .text_color(rgb(if is_inactive {
                                    theme::TEXT_SLATE_500
                                } else {
                                    theme::TEXT_SLATE_400
                                }))
                                .truncate()
                                .child(if conn.username.is_empty() {
                                    "Sem usuário definido".to_string()
                                } else if let Some(dom) =
                                    conn.domain.as_deref().filter(|d| !d.is_empty())
                                {
                                    format!("{dom}\\{}", conn.username)
                                } else {
                                    conn.username.clone()
                                }),
                        ),
                )
                // Feature Badges
                .when(
                    conn.display.use_multimon
                        || conn.resources.redirect_drives
                        || conn.experience.admin_console,
                    |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(4.))
                                .mb(px(if conn.tags.is_empty() { 14. } else { 8. }))
                                .when(is_inactive, |el| el.opacity(0.65))
                                .when(conn.display.use_multimon, |el| {
                                    el.child(feature_badge(
                                        IconName::Monitor,
                                        "Multi-mon",
                                        theme::BLUE_400,
                                        theme::BG_SLATE_800,
                                        theme::TEXT_SLATE_300,
                                        None,
                                    ))
                                })
                                .when(conn.resources.redirect_drives, |el| {
                                    el.child(feature_badge(
                                        IconName::HardDrive,
                                        "Drives",
                                        theme::CYAN_400,
                                        theme::BG_SLATE_800,
                                        theme::TEXT_SLATE_300,
                                        None,
                                    ))
                                })
                                .when(conn.experience.admin_console, |el| {
                                    el.child(feature_badge(
                                        IconName::Shield,
                                        "Admin",
                                        theme::AMBER_400,
                                        theme::AMBER_950,
                                        theme::AMBER_300,
                                        Some(theme::AMBER_800),
                                    ))
                                }),
                        )
                    },
                )
                // Tags
                .when(!conn.tags.is_empty(), |el| {
                    let selected_tag = app.selected_tag.clone();
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(4.))
                            .mb(px(12.))
                            .when(is_inactive, |d| d.opacity(0.75))
                            .children(conn.tags.iter().enumerate().map(|(tag_idx, tag)| {
                                let is_selected = selected_tag.as_deref() == Some(tag.as_str());
                                let tag_click = tag.clone();
                                div()
                                    .id(("card-tag", idx * 1000 + tag_idx))
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(9999.))
                                    .border_1()
                                    .text_size(px(10.))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .when(is_selected, |s| {
                                        s.bg(rgb(theme::BLUE_600))
                                            .border_color(rgb(theme::BLUE_500))
                                            .text_color(rgb(theme::TEXT_WHITE))
                                    })
                                    .when(!is_selected && is_inactive, |s| {
                                        s.bg(theme::color_alpha(theme::INACTIVE_PILL_BG, 0.75))
                                            .border_color(theme::color_alpha(
                                                theme::INACTIVE_PILL_BORDER,
                                                0.55,
                                            ))
                                            .text_color(rgb(theme::INACTIVE_TEXT))
                                            .hover(|h| h.text_color(rgb(theme::TEXT_SLATE_200)))
                                    })
                                    .when(!is_selected && !is_inactive, |s| {
                                        s.bg(theme::color_alpha(theme::BLUE_950, 0.7))
                                            .border_color(theme::color_alpha(theme::BLUE_900, 0.75))
                                            .text_color(rgb(theme::BLUE_300))
                                            .hover(|h| {
                                                h.bg(theme::color_alpha(theme::BLUE_900, 0.9))
                                                    .text_color(rgb(theme::TEXT_WHITE))
                                            })
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if this.selected_tag.as_deref()
                                            == Some(tag_click.as_str())
                                        {
                                            this.selected_tag = None;
                                        } else {
                                            this.selected_tag = Some(tag_click.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(format!("#{tag}"))
                            })),
                    )
                }),
        )
        // Bottom Connect Row
        .child(
            div()
                .pt(px(8.))
                .min_h(px(36.))
                .border_t_1()
                .border_color(if is_inactive {
                    theme::color_alpha(theme::BORDER_INACTIVE, 0.65)
                } else {
                    theme::color_alpha(theme::BORDER_SLATE_800, 0.65)
                })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_SLATE_500))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .overflow_hidden()
                        .when_some(conn.last_connected_at, |el, ts| {
                            el.child(
                                Icon::new(IconName::Clock)
                                    .size(px(11.))
                                    .text_color(rgb(theme::TEXT_SLATE_600)),
                            )
                            .child(div().truncate().child(format_timestamp_pt_br(ts)))
                        })
                        .when(conn.last_connected_at.is_none(), |el| {
                            el.child("Nunca conectado")
                        }),
                )
                .when(!is_inactive, |el| {
                    el.child(
                        div()
                            .id(("card-connect", idx))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(rgb(theme::BLUE_600))
                            .hover(|s| s.bg(rgb(theme::BLUE_500)))
                            .text_color(rgb(theme::TEXT_WHITE))
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .cursor_pointer()
                            .flex_shrink_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.connect_by_id(&conn_id_connect, window, cx);
                            }))
                            .child(Icon::new(IconName::Play).size(px(11.)))
                            .child(if is_connecting {
                                "Iniciando..."
                            } else if is_session_open {
                                "Focar"
                            } else {
                                "Conectar"
                            }),
                    )
                }),
        )
        // Dropdown Context Menu
        .when(menu_open, |el| {
            el.child(
                deferred(
                    div()
                        .id(("card-menu-dropdown", idx))
                        .absolute()
                        .right(px(14.))
                        .top(px(42.))
                        .w(px(176.))
                        .bg(rgb(theme::BG_SLATE_900))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_700))
                        .rounded(px(8.))
                        .shadow_lg()
                        .py(px(4.))
                        .flex()
                        .flex_col()
                        .occlude()
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if this.hovered_card_menu_id.as_deref()
                                    != Some(conn_menu_hover_id.as_str())
                                {
                                    this.hovered_card_menu_id = Some(conn_menu_hover_id.clone());
                                    cx.notify();
                                }
                            } else if this.hovered_card_menu_id.as_deref()
                                == Some(conn_menu_hover_id.as_str())
                            {
                                this.hovered_card_menu_id = None;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(menu_action_item(
                            ("menu-edit", idx),
                            IconName::SquarePen,
                            theme::BLUE_400,
                            theme::TEXT_SLATE_200,
                            "Editar",
                            false,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_card_menu();
                                this.open_edit_connection_modal(conn_edit.clone(), window, cx);
                            }),
                        ))
                        .child(menu_action_item(
                            ("menu-copy", idx),
                            IconName::Copy,
                            theme::TEXT_SLATE_400,
                            theme::TEXT_SLATE_200,
                            "Copiar Endereço",
                            false,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_card_menu();
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    address_copy.clone(),
                                ));
                                this.show_toast("Endereço copiado!", ToastKind::Success, cx);
                            }),
                        ))
                        .when(has_password, |m| {
                            m.child(menu_action_item(
                                ("menu-pwd", idx),
                                IconName::Eye,
                                theme::AMBER_400,
                                theme::TEXT_SLATE_200,
                                "Ver Senha",
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.close_card_menu();
                                    this.open_password_modal(conn_pwd.clone(), cx);
                                }),
                            ))
                        })
                        .child(menu_action_item(
                            ("menu-dup", idx),
                            IconName::Copy,
                            theme::TEXT_SLATE_400,
                            theme::TEXT_SLATE_200,
                            "Duplicar",
                            false,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_card_menu();
                                this.open_duplicate_connection_modal(conn_dup.clone(), window, cx);
                            }),
                        ))
                        .child(menu_action_item(
                            ("menu-inactive", idx),
                            if is_inactive {
                                IconName::Play
                            } else {
                                IconName::CircleStop
                            },
                            if is_inactive {
                                theme::EMERALD_400
                            } else {
                                theme::INACTIVE_TEXT
                            },
                            theme::TEXT_SLATE_200,
                            if is_inactive {
                                "Reativar Conexão"
                            } else {
                                "Marcar como Inativa"
                            },
                            false,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_card_menu();
                                this.toggle_inactive(&conn_inactive, cx);
                            }),
                        ))
                        .child(
                            div()
                                .my(px(4.))
                                .border_t_1()
                                .border_color(rgb(theme::BORDER_SLATE_800)),
                        )
                        .child(menu_action_item(
                            ("menu-del", idx),
                            IconName::Trash,
                            theme::ROSE_400,
                            theme::ROSE_400,
                            "Excluir",
                            true,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_card_menu();
                                this.request_delete_connection(&conn_del_id, cx);
                            }),
                        )),
                )
                .with_priority(1),
            )
        })
        .into_any_element()
}

pub fn render_inactive_pill() -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(theme::color_alpha(theme::INACTIVE_PILL_BG, 0.85))
        .border_1()
        .border_color(theme::color_alpha(theme::INACTIVE_PILL_BORDER, 0.65))
        .text_size(px(10.))
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(theme::INACTIVE_TEXT))
        .child(
            div()
                .w(px(6.))
                .h(px(6.))
                .rounded(px(9999.))
                .bg(rgb(theme::INACTIVE_DOT)),
        )
        .child("Inativa")
        .into_any_element()
}

pub fn render_ping_pill(ping: &PingResult, compact: bool) -> AnyElement {
    let (bg, border, text_color, dot_color) = if ping.online {
        (
            theme::color_alpha(theme::EMERALD_950, 0.7),
            theme::color_alpha(theme::EMERALD_800, 0.45),
            theme::EMERALD_400,
            theme::EMERALD_400,
        )
    } else {
        (
            theme::color_alpha(theme::ROSE_950, 0.7),
            theme::color_alpha(theme::ROSE_800, 0.45),
            theme::ROSE_400,
            theme::ROSE_500,
        )
    };

    let label = if ping.online {
        format!("{}ms", ping.latency_ms.unwrap_or(0))
    } else if compact {
        "Off".to_string()
    } else {
        "Offline".to_string()
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(10.))
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(rgb(text_color))
        .child(div().w(px(6.)).h(px(6.)).rounded(px(9999.)).bg(rgb(dot_color)))
        .child(label)
        .into_any_element()
}

fn feature_badge(
    icon: IconName,
    label: &'static str,
    icon_color: u32,
    bg: u32,
    text_color: u32,
    border: Option<u32>,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(theme::color_alpha(bg, 0.8))
        .when_some(border, |el, b| {
            el.border_1().border_color(theme::color_alpha(b, 0.45))
        })
        .text_size(px(10.))
        .text_color(rgb(text_color))
        .child(Icon::new(icon).size(px(11.)).text_color(rgb(icon_color)))
        .child(label)
        .into_any_element()
}

fn menu_action_item(
    id: (&'static str, usize),
    icon: IconName,
    icon_color: u32,
    text_color: u32,
    label: &'static str,
    danger: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(6.))
        .text_xs()
        .text_color(rgb(text_color))
        .cursor_pointer()
        .hover(move |s| {
            if danger {
                s.bg(theme::color_alpha(theme::ROSE_950, 0.7))
                    .text_color(rgb(theme::ROSE_300))
            } else {
                s.bg(rgb(theme::BG_SLATE_800))
                    .text_color(rgb(theme::TEXT_WHITE))
            }
        })
        .on_click(on_click)
        .child(Icon::new(icon).size(px(13.)).text_color(rgb(icon_color)))
        .child(label)
        .into_any_element()
}

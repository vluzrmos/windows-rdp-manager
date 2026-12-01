use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::models::{DEFAULT_RDP_PORT, RdpConnection};
use crate::ui::app::RdpManagerApp;
use crate::ui::connection_grid::{
    format_timestamp_pt_br, render_inactive_pill, render_ping_pill,
};
use crate::ui::theme;

pub fn render_connection_list(
    app: &RdpManagerApp,
    filtered: &[&RdpConnection],
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let show_ping = !app.settings.disable_ping_status;

    div()
        .w_full()
        .bg(theme::color_alpha(theme::BG_MODAL, 0.85))
        .border_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .rounded(px(12.))
        .overflow_hidden()
        .flex()
        .flex_col()
        // Table Header
        .child(
            div()
                .w_full()
                .px(px(12.))
                .py(px(10.))
                .bg(theme::color_alpha(theme::BG_SLATE_900, 0.9))
                .border_b_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .flex_row()
                .items_center()
                .text_size(px(10.))
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(div().w(px(36.)).text_center().child("FAV"))
                .when(show_ping, |el| el.child(div().w(px(80.)).child("STATUS")))
                .child(div().flex_1().min_w(px(140.)).px(px(8.)).child("NOME"))
                .child(div().w(px(170.)).px(px(8.)).child("HOST / IP"))
                .child(div().w(px(110.)).px(px(8.)).child("GRUPO"))
                .child(div().w(px(140.)).px(px(8.)).child("USUÁRIO"))
                .child(div().w(px(105.)).px(px(8.)).child("ÚLTIMO ACESSO"))
                .child(div().w(px(176.)).text_right().child("AÇÕES")),
        )
        // Rows
        .children(filtered.iter().enumerate().map(|(idx, conn)| {
            let key = format!("{}:{}", conn.host, conn.effective_port());
            let ping = app.ping_results.get(&key);

            let conn_id_dbl = conn.id.clone();
            let conn_id_connect = conn.id.clone();
            let conn_fav = (*conn).clone();
            let conn_inactive = (*conn).clone();
            let conn_edit = (*conn).clone();
            let conn_pwd = (*conn).clone();
            let conn_del_id = conn.id.clone();
            let has_password = conn.has_password.unwrap_or(false);
            let is_inactive = conn.is_inactive;
            let is_connecting = app.connecting_ids.contains(&conn.id);
            let is_session_open = app.sessions.contains_key(&conn.id);

            div()
                .id(("list-row", idx))
                .w_full()
                .px(px(12.))
                .py(px(9.))
                .border_t_1()
                .border_color(if is_inactive {
                    theme::color_alpha(theme::BORDER_INACTIVE, 0.55)
                } else {
                    theme::color_alpha(theme::BORDER_SLATE_800, 0.6)
                })
                .when(is_inactive, |el| {
                    el.bg(theme::color_alpha(theme::BG_CARD_INACTIVE, 0.72))
                })
                .flex()
                .flex_row()
                .items_center()
                .text_xs()
                .text_color(rgb(if is_inactive {
                    theme::TEXT_SLATE_500
                } else {
                    theme::TEXT_SLATE_300
                }))
                .when(!is_inactive, |el| el.cursor_pointer())
                .hover(move |s| {
                    if is_inactive {
                        s.bg(theme::color_alpha(theme::BG_CARD_INACTIVE_HOVER, 0.85))
                    } else {
                        s.bg(theme::color_alpha(theme::BG_SLATE_800, 0.45))
                    }
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if !is_inactive && event.click_count() == 2 {
                        this.connect_by_id(&conn_id_dbl, window, cx);
                    }
                }))
                // Fav
                .child(
                    div()
                        .w(px(36.))
                        .flex()
                        .justify_center()
                        .child({
                            let is_fav = conn.is_favorite;
                            div()
                                .id(("list-fav", idx))
                                .p(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(if is_fav {
                                    theme::AMBER_400
                                } else {
                                    theme::TEXT_SLATE_600
                                }))
                                .hover(|s| s.text_color(rgb(theme::AMBER_400)))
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
                                .child(Icon::new(IconName::Star).size(px(14.)))
                        }),
                )
                // Ping Status
                .when(show_ping, |el| {
                    el.child(
                        div()
                            .w(px(80.))
                            .flex()
                            .items_center()
                            .child(if is_inactive {
                                render_inactive_pill()
                            } else {
                                match ping {
                                    Some(p) => render_ping_pill(p, true),
                                    None => div()
                                        .text_size(px(10.))
                                        .text_color(rgb(theme::TEXT_SLATE_500))
                                        .child("—")
                                        .into_any_element(),
                                }
                            }),
                    )
                })
                // Name
                .child(
                    div()
                        .flex_1()
                        .min_w(px(140.))
                        .px(px(8.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .overflow_hidden()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(if is_inactive {
                                    theme::TEXT_SLATE_300
                                } else {
                                    theme::TEXT_WHITE
                                }))
                                .truncate()
                                .child(conn.name.clone()),
                        )
                        .when(is_inactive && !show_ping, |d| {
                            d.child(render_inactive_pill())
                        })
                        .when(conn.experience.admin_console, |d| {
                            d.child(
                                div()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(3.))
                                    .bg(theme::color_alpha(theme::AMBER_950, 0.8))
                                    .border_1()
                                    .border_color(theme::color_alpha(theme::AMBER_800, 0.5))
                                    .text_size(px(9.))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(rgb(theme::AMBER_400))
                                    .child("ADMIN"),
                            )
                        }),
                )
                // Host & Port
                .child(
                    div()
                        .w(px(170.))
                        .px(px(8.))
                        .truncate()
                        .text_color(rgb(theme::TEXT_SLATE_300))
                        .child(if conn.effective_port() != DEFAULT_RDP_PORT {
                            format!("{}:{}", conn.host, conn.effective_port())
                        } else {
                            conn.host.clone()
                        }),
                )
                // Group
                .child(
                    div()
                        .w(px(110.))
                        .px(px(8.))
                        .overflow_hidden()
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .text_size(px(10.))
                                .text_color(rgb(theme::TEXT_SLATE_300))
                                .truncate()
                                .child(conn.effective_group().to_string()),
                        ),
                )
                // Username
                .child(
                    div()
                        .w(px(140.))
                        .px(px(8.))
                        .truncate()
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child(if conn.username.is_empty() {
                            "vazio".to_string()
                        } else if let Some(dom) =
                            conn.domain.as_deref().filter(|d| !d.is_empty())
                        {
                            format!("{dom}\\{}", conn.username)
                        } else {
                            conn.username.clone()
                        }),
                )
                // Last connected
                .child(
                    div()
                        .w(px(105.))
                        .px(px(8.))
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_500))
                        .child(
                            conn.last_connected_at
                                .map(format_timestamp_pt_br)
                                .unwrap_or_else(|| "—".to_string()),
                        ),
                )
                // Actions
                .child(
                    div()
                        .w(px(176.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(4.))
                        .when(!is_inactive, |el| {
                            el.child(
                                div()
                                    .id(("list-connect", idx))
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(6.))
                                    .bg(rgb(theme::BLUE_600))
                                    .hover(|s| s.bg(rgb(theme::BLUE_500)))
                                    .text_color(rgb(theme::TEXT_WHITE))
                                    .text_size(px(11.))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.connect_by_id(&conn_id_connect, window, cx);
                                    }))
                                    .child(Icon::new(IconName::Play).size(px(10.)))
                                    .child(if is_connecting {
                                        "Iniciando..."
                                    } else if is_session_open {
                                        "Focar"
                                    } else {
                                        "Conectar"
                                    }),
                            )
                        })
                        .child(
                            div()
                                .id(("list-inactive", idx))
                                .p(px(5.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(if is_inactive {
                                    theme::EMERALD_400
                                } else {
                                    theme::TEXT_SLATE_400
                                }))
                                .hover(move |s| {
                                    s.bg(rgb(theme::BG_SLATE_800)).text_color(rgb(
                                        if is_inactive {
                                            theme::EMERALD_400
                                        } else {
                                            theme::TEXT_WHITE
                                        },
                                    ))
                                })
                                .tooltip(move |window, cx| {
                                    Tooltip::new(if is_inactive {
                                        "Reativar conexão"
                                    } else {
                                        "Marcar como inativa"
                                    })
                                    .build(window, cx)
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_inactive(&conn_inactive, cx);
                                }))
                                .child(
                                    Icon::new(if is_inactive {
                                        IconName::Play
                                    } else {
                                        IconName::CircleStop
                                    })
                                    .size(px(13.)),
                                ),
                        )
                        .child(
                            div()
                                .id(("list-edit", idx))
                                .p(px(5.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .hover(|s| {
                                    s.bg(rgb(theme::BG_SLATE_800))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                                .tooltip(|window, cx| Tooltip::new("Editar").build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_edit_connection_modal(conn_edit.clone(), window, cx);
                                }))
                                .child(Icon::new(IconName::SquarePen).size(px(13.))),
                        )
                        .when(has_password, |el| {
                            el.child(
                                div()
                                    .id(("list-pwd", idx))
                                    .p(px(5.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .hover(|s| {
                                        s.bg(rgb(theme::BG_SLATE_800))
                                            .text_color(rgb(theme::AMBER_400))
                                    })
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Ver senha").build(window, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_password_modal(conn_pwd.clone(), cx);
                                    }))
                                    .child(Icon::new(IconName::Eye).size(px(13.))),
                            )
                        })
                        .child(
                            div()
                                .id(("list-del", idx))
                                .p(px(5.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .hover(|s| {
                                    s.bg(rgb(theme::BG_SLATE_800))
                                        .text_color(rgb(theme::ROSE_400))
                                })
                                .tooltip(|window, cx| Tooltip::new("Excluir").build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.request_delete_connection(&conn_del_id, cx);
                                }))
                                .child(Icon::new(IconName::Trash).size(px(13.))),
                        ),
                )
        }))
        .into_any_element()
}

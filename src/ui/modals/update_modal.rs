use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px, relative};

use crate::build_info;
use crate::platform::window_control;
use crate::services::updater::{UpdateStatus, format_bytes};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    NoticeKind, action_button, modal_backdrop, modal_footer, modal_header, notice, section,
};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{ButtonKind, card, glyph, icon};

pub fn render_update_modal(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let Some(release) = app.update_status.release().cloned() else {
        return div().into_any_element();
    };
    let p = theme::palette(cx);
    let is_downloading = matches!(app.update_status, UpdateStatus::Downloading { .. });
    let is_installing = matches!(app.update_status, UpdateStatus::Installing(_));
    let is_ready = matches!(app.update_status, UpdateStatus::ReadyToInstall { .. });
    let html_url = release.html_url.clone();

    let mut subtitle = format!("Você usa a {}", build_info::APP_VERSION);
    if release.asset_size > 0 {
        subtitle.push_str(&format!(
            " · download de {}",
            format_bytes(release.asset_size)
        ));
    }
    let header = modal_header(
        "upd-close",
        Some(
            div()
                .text_color(p.accent)
                .child(icon(glyph::DOWNLOAD, 28.))
                .into_any_element(),
        ),
        format!("Versão {} disponível", release.version),
        subtitle,
        None,
        cx.listener(|this, _, _, cx| {
            this.is_update_modal_open = false;
            cx.notify();
        }),
        &p,
    );

    let notes = if release.notes.trim().is_empty() {
        "Nenhuma nota de lançamento informada para esta versão.".to_string()
    } else {
        release.notes.clone()
    };
    let show_manual_hint =
        !app.settings.auto_update_enabled && !is_downloading && !is_installing && !is_ready;
    let body = div()
        .px(px(24.))
        .flex()
        .flex_col()
        .min_h_0()
        .gap(px(12.))
        .child(section(
            "Novidades",
            card(&p)
                .w_full()
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .max_h(px(240.))
                        .overflow_y_scrollbar()
                        .px(px(16.))
                        .py(px(12.))
                        .text_sm()
                        .text_color(p.muted)
                        .child(notes),
                )
                .into_any_element(),
        ))
        .children(progress(&app.update_status, app.sessions.len(), &p))
        .when(show_manual_hint, |el| {
            el.child(div().text_xs().text_color(p.muted).child(
                "A atualização automática está desativada nas configurações. Você ainda pode atualizar por aqui.",
            ))
        })
        .into_any_element();

    let footer = modal_footer(
        vec![
            action_button(
                "upd-confirm",
                ButtonKind::Accent,
                None,
                if is_installing {
                    "Instalando..."
                } else if is_downloading {
                    "Baixando..."
                } else if is_ready {
                    "Reiniciar e atualizar"
                } else {
                    "Baixar e instalar"
                },
                is_downloading || is_installing,
                cx.listener(|this, _, window, cx| this.confirm_and_install_update(window, cx)),
                &p,
            ),
            action_button(
                "upd-open-github",
                ButtonKind::Standard,
                None,
                "Ver no GitHub",
                false,
                move |_, _, _| window_control::open_external_url(&html_url),
                &p,
            ),
        ],
        Some(action_button(
            "upd-later",
            ButtonKind::Subtle,
            None,
            if is_downloading { "Ocultar" } else { "Depois" },
            false,
            cx.listener(|this, _, _, cx| {
                this.is_update_modal_open = false;
                cx.notify();
            }),
            &p,
        )),
    );

    modal_backdrop(
        "upd-backdrop",
        512.,
        cx.listener(|this, _, _, cx| {
            this.is_update_modal_open = false;
            cx.notify();
        }),
        header,
        None,
        body,
        footer.into_any_element(),
        &p,
    )
}

fn progress(status: &UpdateStatus, active_sessions: usize, p: &Palette) -> Option<AnyElement> {
    match status {
        UpdateStatus::Downloading {
            downloaded, total, ..
        } => {
            let fraction = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0., 1.)
            } else {
                0.
            };
            let label = if *total > 0 {
                format!(
                    "Baixando {} de {} ({:.0}%)",
                    format_bytes(*downloaded),
                    format_bytes(*total),
                    fraction * 100.
                )
            } else {
                format!("Baixando {}", format_bytes(*downloaded))
            };
            Some(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().text_sm().child(label))
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(p.control_hover)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded(px(2.))
                                    .bg(p.accent),
                            ),
                    )
                    .into_any_element(),
            )
        }
        UpdateStatus::Installing(_) => Some(
            notice(
                NoticeKind::Info,
                "Aplicando a atualização. O aplicativo será reiniciado automaticamente.",
                p,
            )
            .into_any_element(),
        ),
        UpdateStatus::ReadyToInstall { release, .. } => {
            let mut message = format!("Versão {} baixada e pronta para instalar.", release.version);
            match active_sessions {
                0 => {}
                1 => message.push_str(" Há 1 sessão aberta, que será encerrada."),
                n => message.push_str(&format!(" Há {n} sessões abertas, que serão encerradas.")),
            }
            Some(notice(NoticeKind::Success, message, p).into_any_element())
        }
        _ => None,
    }
}

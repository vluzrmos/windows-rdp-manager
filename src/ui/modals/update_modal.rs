use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::build_info;
use crate::platform::window_control;
use crate::services::updater::{UpdateStatus, format_bytes};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{modal_backdrop, modal_header, primary_btn, secondary_btn};
use crate::ui::theme;

pub fn render_update_modal(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let Some(release) = app.update_status.release().cloned() else {
        return div().into_any_element();
    };

    let current_version = build_info::APP_VERSION;
    let is_downloading = matches!(app.update_status, UpdateStatus::Downloading { .. });
    let is_installing = matches!(app.update_status, UpdateStatus::Installing(_));
    let is_ready = matches!(app.update_status, UpdateStatus::ReadyToInstall { .. });
    let active_sessions_count = app.sessions.len();
    let html_url = release.html_url.clone();

    let subtitle = format!(
        "v{current_version} → v{}",
        release.version
    );

    let header = modal_header(
        "upd-close",
        IconName::Download,
        theme::EMERALD_400,
        theme::EMERALD_800,
        theme::EMERALD_400,
        "Nova Atualização Disponível",
        Some(subtitle),
        None,
        cx.listener(|this, _, _, cx| {
            this.is_update_modal_open = false;
            cx.notify();
        }),
    );

    let notes_text = if release.notes.trim().is_empty() {
        "Nenhuma nota de lançamento informada para esta versão.".to_string()
    } else {
        release.notes.clone()
    };

    let size_text = if release.asset_size > 0 {
        format!("Tamanho do download: {}", format_bytes(release.asset_size))
    } else {
        String::new()
    };

    let progress_section: Option<AnyElement> = match &app.update_status {
        UpdateStatus::Downloading {
            downloaded, total, ..
        } => {
            let pct = if *total > 0 {
                ((*downloaded as f32 / *total as f32) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let label = if *total > 0 {
                format!(
                    "Baixando atualização... {} / {} ({:.0}%)",
                    format_bytes(*downloaded),
                    format_bytes(*total),
                    pct
                )
            } else {
                format!("Baixando atualização... {}", format_bytes(*downloaded))
            };
            Some(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(theme::BG_SLATE_900))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SLATE_800))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(rgb(theme::BLUE_300))
                            .child(label),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded(px(9999.))
                            .bg(rgb(theme::BG_SLATE_800))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui_kit::relative(pct / 100.0))
                                    .rounded(px(9999.))
                                    .bg(rgb(theme::BLUE_500)),
                            ),
                    )
                    .into_any_element(),
            )
        }
        UpdateStatus::Installing(_) => Some(
            div()
                .w_full()
                .p(px(12.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::EMERALD_950, 0.7))
                .border_1()
                .border_color(rgb(theme::EMERALD_800))
                .text_xs()
                .text_color(rgb(theme::EMERALD_400))
                .child("Aplicando atualização... O aplicativo será reiniciado automaticamente.")
                .into_any_element(),
        ),
        UpdateStatus::ReadyToInstall { .. } => Some(
            div()
                .w_full()
                .p(px(12.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::EMERALD_950, 0.6))
                .border_1()
                .border_color(rgb(theme::EMERALD_800))
                .text_xs()
                .text_color(rgb(theme::EMERALD_400))
                .child(if active_sessions_count > 0 {
                    format!(
                        "Atualização v{} baixada! Há {active_sessions_count} sessão(ões) RDP ativa(s). Você pode reiniciar agora ou aguardar encerrar as sessões.",
                        release.version
                    )
                } else {
                    format!("Atualização v{} baixada e pronta para instalar.", release.version)
                })
                .into_any_element(),
        ),
        _ => None,
    };

    let body = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(rgb(theme::BG_SLATE_900))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::TEXT_WHITE))
                                .child(format!("Windows RDP Manager {}", release.name)),
                        )
                        .when(!size_text.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .child(size_text),
                            )
                        }),
                )
                .child(
                    div()
                        .id("upd-open-github")
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(rgb(theme::BG_SLATE_800))
                        .hover(|s| {
                            s.bg(rgb(theme::BG_SLATE_700))
                                .text_color(rgb(theme::TEXT_WHITE))
                        })
                        .text_size(px(11.))
                        .text_color(rgb(theme::BLUE_400))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.))
                        .cursor_pointer()
                        .on_click(move |_, _, _| {
                            window_control::open_external_url(&html_url);
                        })
                        .child(Icon::new(IconName::ExternalLink).size(px(12.)))
                        .child("Ver no GitHub"),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_SLATE_300))
                        .child("Novidades da versão"),
                )
                .child(
                    div()
                        .w_full()
                        .max_h(px(220.))
                        .overflow_y_scrollbar()
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(theme::color_alpha(theme::BG_SLATE_950, 0.7))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SLATE_800))
                        .text_xs()
                        .text_color(rgb(theme::TEXT_SLATE_300))
                        .child(notes_text),
                ),
        )
        .when_some(progress_section, |el, p| el.child(p))
        .when(
            !app.settings.auto_update_enabled && !is_downloading && !is_installing && !is_ready,
            |el| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child("A atualização automática está desativada nas configurações. Você ainda pode atualizar manualmente clicando abaixo."),
                )
            },
        )
        .into_any_element();

    let primary_label = if is_installing {
        "Instalando..."
    } else if is_downloading {
        "Baixando..."
    } else if is_ready {
        "Reiniciar e Atualizar"
    } else {
        "Atualizar Agora"
    };

    let footer = div()
        .px(px(24.))
        .py(px(16.))
        .border_t_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.))
        .child(secondary_btn(
            "upd-later",
            if is_downloading { "Ocultar" } else { "Depois" },
            cx.listener(|this, _, _, cx| {
                this.is_update_modal_open = false;
                cx.notify();
            }),
        ))
        .child(primary_btn(
            "upd-confirm",
            primary_label,
            Some(IconName::Download),
            is_downloading || is_installing,
            cx.listener(|this, _, window, cx| {
                this.confirm_and_install_update(window, cx);
            }),
        ))
        .into_any_element();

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
        footer,
    )
}

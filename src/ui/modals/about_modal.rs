use chrono::{DateTime, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, img, px, rgb,
};

use crate::build_info;
use crate::platform::window_control::{self, REPOSITORY_URL};
use crate::services::updater::UpdateStatus;
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{modal_backdrop, modal_header};
use crate::ui::theme;
use crate::ui::title_bar::app_icon_image;

const AUTHOR: &str = "Vagner Luz do Carmo";

pub fn render_about_modal(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let version = build_info::APP_VERSION;
    let version_label = match build_info::build_number() {
        Some(n) => format!("v{version} (build {n})"),
        None => format!("v{version} (desenvolvimento)"),
    };

    let date_label = build_info::build_date()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| {
            let local: DateTime<Local> = dt.into();
            local.format("%d/%m/%Y %H:%M").to_string()
        })
        .unwrap_or_else(|| "—".to_string());

    let header = modal_header(
        "about-close",
        IconName::Info,
        theme::BLUE_400,
        theme::BLUE_500,
        theme::BLUE_500,
        "Sobre",
        None,
        None,
        cx.listener(|this, _, _, cx| {
            this.is_about_open = false;
            cx.notify();
        }),
    );

    let body = div()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .child(img(app_icon_image()).w(px(48.)).h(px(48.)).flex_shrink_0())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_base()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(rgb(theme::TEXT_WHITE))
                                .child("Windows RDP Manager"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .child("Gerenciador de perfis e conexões RDP para Windows"),
                        ),
                ),
        )
        .child(
            div()
                .bg(rgb(theme::BG_SLATE_900))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .rounded(px(8.))
                .flex()
                .flex_col()
                .child(info_row(IconName::Info, "Autor", AUTHOR.to_string(), false))
                .child(info_row(IconName::Activity, "Versão", version_label, true))
                .child(info_row(IconName::Clock, "Data do build", date_label, true))
                .child(link_row(
                    "about-github",
                    IconName::Folder,
                    "GitHub",
                    "vluzrmos/windows-rdp-manager",
                    REPOSITORY_URL,
                ))
                .child(link_row(
                    "about-license",
                    IconName::Shield,
                    "Licença",
                    "MIT",
                    "https://github.com/vluzrmos/windows-rdp-manager/blob/main/LICENSE.md",
                )),
        )
        .child(render_about_update_bar(app, cx))
        .into_any_element();

    modal_backdrop(
        "about-backdrop",
        448.,
        cx.listener(|this, _, _, cx| {
            this.is_about_open = false;
            cx.notify();
        }),
        header,
        None,
        body,
        div().into_any_element(),
    )
}

fn info_row(icon: IconName, label: &str, value: String, border_top: bool) -> AnyElement {
    let el = div()
        .px(px(12.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .text_xs()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(Icon::new(icon).size(px(14.)))
                .child(label.to_string()),
        )
        .child(div().text_color(rgb(theme::TEXT_SLATE_200)).child(value));
    if border_top {
        el.border_t_1()
            .border_color(rgb(theme::BORDER_SLATE_800))
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

fn link_row(
    id: &'static str,
    icon: IconName,
    label: &str,
    link_text: &str,
    url: &'static str,
) -> AnyElement {
    div()
        .px(px(12.))
        .py(px(8.))
        .border_t_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .text_xs()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(Icon::new(icon).size(px(14.)))
                .child(label.to_string()),
        )
        .child(
            div()
                .id(id)
                .text_color(rgb(theme::BLUE_400))
                .hover(|s| s.text_color(rgb(theme::BLUE_300)))
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    window_control::open_external_url(url);
                })
                .child(link_text.to_string()),
        )
        .into_any_element()
}

fn render_about_update_bar(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let (status_text, status_color, btn_label, btn_disabled, open_modal_on_click) =
        match &app.update_status {
            UpdateStatus::Checking => (
                "Verificando atualizações...".to_string(),
                theme::BLUE_400,
                "Verificando...",
                true,
                false,
            ),
            UpdateStatus::UpToDate => (
                "Você está usando a versão mais recente.".to_string(),
                theme::EMERALD_400,
                "Verificar novamente",
                false,
                false,
            ),
            UpdateStatus::Available(rel) => (
                format!("Nova versão disponível: v{}", rel.version),
                theme::EMERALD_400,
                "Ver atualização",
                false,
                true,
            ),
            UpdateStatus::Downloading { release, .. } => (
                format!("Baixando v{}...", release.version),
                theme::BLUE_400,
                "Ver progresso",
                false,
                true,
            ),
            UpdateStatus::ReadyToInstall { release, .. } => (
                format!("Atualização v{} pronta para instalar.", release.version),
                theme::EMERALD_400,
                "Instalar agora",
                false,
                true,
            ),
            UpdateStatus::Installing(rel) => (
                format!("Instalando v{}...", rel.version),
                theme::EMERALD_400,
                "Instalando...",
                true,
                false,
            ),
            UpdateStatus::Error(err) => (
                format!("Erro ao verificar: {err}"),
                theme::ROSE_400,
                "Tentar novamente",
                false,
                false,
            ),
            UpdateStatus::Idle => (
                "Verificar novos releases no GitHub".to_string(),
                theme::TEXT_SLATE_400,
                "Verificar atualizações",
                false,
                false,
            ),
        };

    div()
        .w_full()
        .p(px(12.))
        .rounded(px(8.))
        .bg(rgb(theme::BG_SLATE_900))
        .border_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .text_color(rgb(status_color))
                .child(status_text),
        )
        .child(
            div()
                .id("about-check-update")
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(rgb(theme::BG_SLATE_800))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_700))
                .text_size(px(11.))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(rgb(if btn_disabled {
                    theme::TEXT_SLATE_500
                } else {
                    theme::TEXT_SLATE_200
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.))
                .flex_shrink_0()
                .when(!btn_disabled, |s| {
                    s.cursor_pointer().hover(|h| {
                        h.bg(rgb(theme::BG_SLATE_700))
                            .text_color(rgb(theme::TEXT_WHITE))
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if btn_disabled {
                        return;
                    }
                    if open_modal_on_click {
                        this.is_about_open = false;
                        this.is_update_modal_open = true;
                        cx.notify();
                    } else {
                        this.check_for_updates(true, cx);
                    }
                }))
                .child(
                    Icon::new(if open_modal_on_click {
                        IconName::Download
                    } else {
                        IconName::RefreshCw
                    })
                    .size(px(12.)),
                )
                .child(btn_label),
        )
        .into_any_element()
}

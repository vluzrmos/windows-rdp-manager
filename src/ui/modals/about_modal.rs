use chrono::{DateTime, Local};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, img, px,
};

use crate::build_info;
use crate::platform::window_control::{self, REPOSITORY_URL};
use crate::services::updater::UpdateStatus;
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    NoticeKind, action_button, modal_backdrop, modal_footer, modal_header, notice, rows_card,
};
use crate::ui::theme;
use crate::ui::title_bar::app_icon_image;
use crate::ui::widgets::{ButtonKind, glyph};

const AUTHOR: &str = "Vagner Luz do Carmo";
const LICENSE_URL: &str = "https://github.com/vluzrmos/windows-rdp-manager/blob/main/LICENSE.md";

pub fn render_about_modal(app: &RdpManagerApp, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let p = theme::palette(cx);
    let version = build_info::APP_VERSION;
    let version_label = match build_info::build_number() {
        Some(n) => format!("{version} (build {n})"),
        None => format!("{version} (desenvolvimento)"),
    };
    let date_label = build_info::build_date()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or_else(
            || "—".to_string(),
            |date| {
                date.with_timezone(&Local)
                    .format("%d/%m/%Y %H:%M")
                    .to_string()
            },
        );

    let header = modal_header(
        "about-close",
        Some(img(app_icon_image()).size(px(48.)).into_any_element()),
        "Windows RDP Manager",
        "Gerenciador de conexões RDP",
        None,
        cx.listener(|this, _, _, cx| {
            this.is_about_open = false;
            cx.notify();
        }),
        &p,
    );

    let row = |label: &'static str, value: AnyElement| {
        div()
            .w_full()
            .min_h(px(44.))
            .px(px(16.))
            .py(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .text_sm()
            .child(label)
            .child(value)
            .into_any_element()
    };
    let text = |value: SharedString| div().text_color(p.muted).child(value).into_any_element();

    let (status, action) = update_state(&app.update_status);
    let body = div()
        .px(px(24.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(rows_card(
            vec![
                row("Versão", text(version_label.into())),
                row("Data do build", text(date_label.into())),
                row(
                    "Licença",
                    div()
                        .id("about-license")
                        .text_color(p.accent)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(|_, _, _| window_control::open_external_url(LICENSE_URL))
                        .child("MIT")
                        .into_any_element(),
                ),
                row("Autor", text(AUTHOR.into())),
            ],
            &p,
        ))
        .children(status.map(|(kind, message)| notice(kind, message, &p)))
        .into_any_element();

    let footer = modal_footer(
        vec![
            action_button(
                "about-github",
                ButtonKind::Accent,
                Some(glyph::OPEN_WINDOW),
                "Abrir no GitHub",
                false,
                |_, _, _| window_control::open_external_url(REPOSITORY_URL),
                &p,
            ),
            action_button(
                "about-check-update",
                ButtonKind::Standard,
                Some(match action {
                    UpdateAction::Open(_) => glyph::DOWNLOAD,
                    _ => glyph::REFRESH,
                }),
                match action {
                    UpdateAction::Check => "Verificar atualizações",
                    UpdateAction::Open(label) | UpdateAction::Wait(label) => label,
                },
                matches!(action, UpdateAction::Wait(_)),
                cx.listener(move |this, _, _, cx| {
                    if matches!(action, UpdateAction::Open(_)) {
                        this.is_about_open = false;
                        this.is_update_modal_open = true;
                        cx.notify();
                    } else {
                        this.check_for_updates(true, cx);
                    }
                }),
                &p,
            ),
        ],
        None,
    );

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
        footer.into_any_element(),
        &p,
    )
}

#[derive(Clone, Copy)]
enum UpdateAction {
    Check,
    Open(&'static str),
    Wait(&'static str),
}

fn update_state(status: &UpdateStatus) -> (Option<(NoticeKind, String)>, UpdateAction) {
    match status {
        UpdateStatus::Idle => (None, UpdateAction::Check),
        UpdateStatus::Checking => (None, UpdateAction::Wait("Verificando...")),
        UpdateStatus::UpToDate => (
            Some((
                NoticeKind::Success,
                "Você está usando a versão mais recente.".to_string(),
            )),
            UpdateAction::Check,
        ),
        UpdateStatus::Available(release) => (
            Some((
                NoticeKind::Info,
                format!("Versão {} disponível.", release.version),
            )),
            UpdateAction::Open("Ver atualização"),
        ),
        UpdateStatus::Downloading { release, .. } => (
            Some((
                NoticeKind::Info,
                format!("Baixando a versão {}...", release.version),
            )),
            UpdateAction::Open("Ver progresso"),
        ),
        UpdateStatus::ReadyToInstall { release, .. } => (
            Some((
                NoticeKind::Success,
                format!("Versão {} pronta para instalar.", release.version),
            )),
            UpdateAction::Open("Instalar agora"),
        ),
        UpdateStatus::Installing(release) => (
            Some((
                NoticeKind::Info,
                format!("Instalando a versão {}...", release.version),
            )),
            UpdateAction::Wait("Instalando..."),
        ),
        UpdateStatus::Error(error) => (
            Some((
                NoticeKind::Error,
                format!("Não foi possível verificar: {error}"),
            )),
            UpdateAction::Check,
        ),
    }
}

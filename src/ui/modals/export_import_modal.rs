use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::platform::file_dialog;
use crate::platform::window_control::hwnd_from_window;
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    field_label, input_container, modal_backdrop, modal_header, primary_btn, secondary_btn,
};
use crate::ui::theme;
use crate::ui::toast::ToastKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportImportTab {
    Export,
    Import,
}

pub struct ExportImportModalState {
    pub tab: ExportImportTab,
    pub export_password: Entity<InputState>,
    pub export_password_confirm: Entity<InputState>,
    pub exported_data: Option<String>,
    pub export_error: Option<String>,
    pub is_exporting: bool,
    /// Falha ao gravar o arquivo `.rdpbackup` no disco.
    pub save_error: Option<SaveFileError>,

    pub import_payload: Entity<TextareaState>,
    pub import_password: Entity<InputState>,
    pub import_success: Option<String>,
    pub import_error: Option<String>,
    pub is_importing: bool,
}

#[derive(Debug, Clone)]
pub struct SaveFileError {
    pub path: String,
    pub detail: String,
    /// Provável bloqueio do Acesso Controlado a Pastas (Windows Defender).
    pub blocked_by_defender: bool,
}

impl SaveFileError {
    /// O Acesso Controlado a Pastas do Defender bloqueia apps não permitidos de
    /// gravar em pastas protegidas (Documentos, Imagens, Área de Trabalho —
    /// inclusive quando redirecionadas para o OneDrive) e o driver devolve
    /// `ERROR_FILE_NOT_FOUND` (os error 2) ou acesso negado, mesmo com a pasta
    /// existindo.
    pub fn from_io(path: &std::path::Path, err: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        let parent_exists = path.parent().is_some_and(|p| p.is_dir());
        let blocked_by_defender = parent_exists
            && matches!(err.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied);
        Self {
            path: path.display().to_string(),
            detail: err.to_string(),
            blocked_by_defender,
        }
    }
}

impl ExportImportModalState {
    pub fn new(window: &mut Window, cx: &mut Context<RdpManagerApp>) -> Self {
        let export_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Crie uma senha forte")
                .masked(true)
        });
        let export_password_confirm = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Repita a senha")
                .masked(true)
        });
        let import_payload = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(r#"{"salt": "...", "data": "..."}"#)
        });
        let import_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Digite a senha do backup")
                .masked(true)
        });

        Self {
            tab: ExportImportTab::Export,
            export_password,
            export_password_confirm,
            exported_data: None,
            export_error: None,
            is_exporting: false,
            save_error: None,
            import_payload,
            import_password,
            import_success: None,
            import_error: None,
            is_importing: false,
        }
    }
}

pub fn render_export_import_modal(
    state: &ExportImportModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let header = modal_header(
        "exp-close",
        IconName::ShieldCheck,
        theme::BLUE_400,
        theme::BLUE_600,
        theme::BLUE_500,
        "Backup e Migração de Conexões",
        Some("Exportação criptografada com Argon2id + AES-256-GCM".to_string()),
        None,
        cx.listener(|this, _, _, cx| {
            this.export_import_modal = None;
            cx.notify();
        }),
    );

    let tabs = div()
        .flex()
        .flex_row()
        .border_b_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_950, 0.4))
        .text_xs()
        .flex_shrink_0()
        .child(tab_button(
            "tab-export",
            IconName::Download,
            "Exportar Perfis",
            state.tab == ExportImportTab::Export,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.export_import_modal {
                    m.tab = ExportImportTab::Export;
                    cx.notify();
                }
            }),
        ))
        .child(tab_button(
            "tab-import",
            IconName::Upload,
            "Importar Backup",
            state.tab == ExportImportTab::Import,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.export_import_modal {
                    m.tab = ExportImportTab::Import;
                    cx.notify();
                }
            }),
        ))
        .into_any_element();

    let body = div()
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(match state.tab {
            ExportImportTab::Export => render_export_tab(state, cx),
            ExportImportTab::Import => render_import_tab(state, cx),
        })
        .into_any_element();

    let footer = div()
        .px(px(24.))
        .py(px(16.))
        .border_t_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
        .flex()
        .flex_row()
        .justify_end()
        .child(secondary_btn(
            "exp-footer-close",
            "Fechar",
            cx.listener(|this, _, _, cx| {
                this.export_import_modal = None;
                cx.notify();
            }),
        ))
        .into_any_element();

    modal_backdrop(
        "exp-backdrop",
        512.,
        cx.listener(|this, _, _, cx| {
            this.export_import_modal = None;
            cx.notify();
        }),
        header,
        Some(tabs),
        body,
        footer,
    )
}

fn tab_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex_1()
        .py(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .cursor_pointer()
        .border_b_2()
        .when(active, |s| {
            s.border_color(rgb(theme::BLUE_500))
                .text_color(rgb(theme::BLUE_400))
        })
        .when(!active, |s| {
            s.border_color(gpui_kit::transparent_black())
                .text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.text_color(rgb(theme::TEXT_SLATE_200)))
        })
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .on_click(on_click)
        .child(Icon::new(icon).size(px(14.)))
        .child(label)
        .into_any_element()
}

fn render_export_tab(
    state: &ExportImportModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    if let Some(data) = &state.exported_data {
        let data_save = data.clone();
        let data_copy = data.clone();
        return div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme::color_alpha(theme::EMERALD_950, 0.5))
                    .border_1()
                    .border_color(rgb(theme::EMERALD_800))
                    .text_xs()
                    .text_color(rgb(0x6ee7b7))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(IconName::Check)
                            .size(px(15.))
                            .text_color(rgb(theme::EMERALD_400)),
                    )
                    .child("Backup gerado e criptografado com sucesso!"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .child(
                        div().flex_1().child(primary_btn(
                            "exp-save-file",
                            "Baixar Arquivo (.rdpbackup)",
                            Some(IconName::Download),
                            false,
                            cx.listener(move |_, _, window, cx| {
                                let default_name = format!(
                                    "rdp_backup_{}.rdpbackup",
                                    Local::now().format("%Y-%m-%d")
                                );
                                let data_save = data_save.clone();
                                // Diálogo nativo (IFileSaveDialog) em thread separada; suporta
                                // pastas sincronizadas na nuvem (OneDrive etc.).
                                let opts = file_dialog::SaveDialogOptions {
                                    parent: hwnd_from_window(window),
                                    title: Some("Salvar backup como...".into()),
                                    file_name: default_name,
                                    filter_name: "RDP Backup".into(),
                                    extension: "rdpbackup".into(),
                                };
                                cx.spawn(async move |this, cx| {
                                    let Some(path) = file_dialog::save_file(opts).await else {
                                        return;
                                    };
                                    let write_res = cx
                                        .background_executor()
                                        .spawn(async move {
                                            std::fs::write(&path, data_save.as_bytes())
                                                .map_err(|e| SaveFileError::from_io(&path, &e))
                                        })
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        let ok = write_res.is_ok();
                                        if let Some(m) = &mut app.export_import_modal {
                                            m.save_error = write_res.err();
                                        }
                                        if ok {
                                            app.show_toast(
                                                "Backup salvo com sucesso!",
                                                ToastKind::Success,
                                                cx,
                                            );
                                        } else {
                                            app.show_toast(
                                                "Não foi possível salvar o arquivo de backup.",
                                                ToastKind::Error,
                                                cx,
                                            );
                                        }
                                    });
                                })
                                .detach();
                            }),
                        )),
                    )
                    .child(secondary_btn(
                        "exp-copy-text",
                        "Copiar Texto",
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(data_copy.clone()));
                            this.show_toast(
                                "Backup copiado para a área de transferência!",
                                ToastKind::Success,
                                cx,
                            );
                        }),
                    )),
            )
            .when_some(state.save_error.as_ref(), |el, err| {
                el.child(save_error_box(err, cx))
            })
            .child(
                div()
                    .id("exp-reset-btn")
                    .text_center()
                    .text_xs()
                    .text_color(rgb(theme::TEXT_SLATE_400))
                    .hover(|s| s.text_color(rgb(theme::TEXT_SLATE_200)))
                    .cursor_pointer()
                    .pt(px(4.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(m) = &mut this.export_import_modal {
                            m.exported_data = None;
                            m.export_error = None;
                            m.save_error = None;
                            m.export_password
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            m.export_password_confirm
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            cx.notify();
                        }
                    }))
                    .child("Fazer outra exportação"),
            )
            .into_any_element();
    }

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .p(px(12.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::BLUE_950, 0.35))
                .border_1()
                .border_color(theme::color_alpha(theme::BLUE_900, 0.55))
                .text_xs()
                .text_color(rgb(theme::BLUE_300))
                .child("Defina uma senha mestra para proteger o arquivo exportado. As senhas de conexão serão criptografadas com AES-256-GCM e só poderão ser restauradas com esta mesma senha."),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Senha Mestra do Backup"))
                .child(input_container(
                    Input::new(&state.export_password)
                        .appearance(false)
                        .bordered(false)
                        .mask_toggle()
                        .into_any_element(),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Confirmar Senha Mestra"))
                .child(input_container(
                    Input::new(&state.export_password_confirm)
                        .appearance(false)
                        .bordered(false)
                        .mask_toggle()
                        .into_any_element(),
                )),
        )
        .when_some(state.export_error.as_ref(), |el, err| {
            el.child(error_box(err))
        })
        .child(primary_btn(
            "exp-submit",
            if state.is_exporting {
                "Gerando Backup..."
            } else {
                "Gerar Arquivo Criptografado"
            },
            Some(IconName::Download),
            state.is_exporting,
            cx.listener(|this, _, _, cx| {
                this.submit_export_backup(cx);
            }),
        ))
        .into_any_element()
}

fn render_import_tab(
    state: &ExportImportModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(field_label("Arquivo de Backup (.rdpbackup ou .json)"))
                .child(secondary_btn(
                    "imp-pick-file",
                    "Selecionar Arquivo...",
                    cx.listener(|_, _, window, cx| {
                        let window_handle = window.window_handle();
                        // Usa diálogo assíncrono em thread separada para não abrir um
                        // message loop Win32 aninhado na thread da UI do GPUI (o que
                        // causa panic por borrow reentrante).
                        let dialog = rfd::AsyncFileDialog::new()
                            .set_parent(window)
                            .add_filter("RDP Backup", &["rdpbackup", "json"]);
                        cx.spawn(async move |this, cx| {
                            let Some(file) = dialog.pick_file().await else {
                                return;
                            };
                            let path = file.path().to_path_buf();
                            let read_res = cx
                                .background_executor()
                                .spawn(async move { std::fs::read_to_string(&path) })
                                .await;
                            let _ = cx.update_window(window_handle, |_, window, cx| {
                                let _ = this.update(cx, |app, cx| match read_res {
                                    Ok(content) => {
                                        if let Some(m) = &mut app.export_import_modal {
                                            m.import_payload
                                                .update(cx, |s, cx| s.set_value(content, window, cx));
                                            m.import_error = None;
                                            cx.notify();
                                        }
                                    }
                                    Err(e) => {
                                        if let Some(m) = &mut app.export_import_modal {
                                            m.import_error =
                                                Some(format!("Erro ao ler arquivo: {e}"));
                                            cx.notify();
                                        }
                                    }
                                });
                            });
                        })
                        .detach();
                    }),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Ou Cole o Conteúdo do Backup Aqui"))
                .child(input_container(
                    Textarea::new(&state.import_payload)
                        .h(px(100.))
                        .appearance(false)
                        .bordered(false)
                        .into_any_element(),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Senha Mestra Usada na Exportação"))
                .child(input_container(
                    Input::new(&state.import_password)
                        .appearance(false)
                        .bordered(false)
                        .mask_toggle()
                        .into_any_element(),
                )),
        )
        .when_some(state.import_error.as_ref(), |el, err| {
            el.child(error_box(err))
        })
        .when_some(state.import_success.as_ref(), |el, msg| {
            el.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme::color_alpha(theme::EMERALD_950, 0.5))
                    .border_1()
                    .border_color(rgb(theme::EMERALD_800))
                    .text_xs()
                    .text_color(rgb(0x6ee7b7))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(IconName::Check)
                            .size(px(15.))
                            .text_color(rgb(theme::EMERALD_400)),
                    )
                    .child(msg.clone()),
            )
        })
        .child(primary_btn(
            "imp-submit",
            if state.is_importing {
                "Importando..."
            } else {
                "Restaurar e Importar Perfis"
            },
            Some(IconName::Upload),
            state.is_importing,
            cx.listener(|this, _, _, cx| {
                this.submit_import_backup(cx);
            }),
        ))
        .into_any_element()
}

/// Aviso de falha ao gravar o backup. Quando o erro indica bloqueio do Acesso
/// Controlado a Pastas, explica a causa e oferece atalho para a tela do Defender.
fn save_error_box(err: &SaveFileError, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let (title, body) = if err.blocked_by_defender {
        (
            "Gravação bloqueada pelo Windows Defender",
            "O Acesso Controlado a Pastas (proteção contra ransomware) impediu o \
             Windows RDP Manager de gravar nesta pasta. Permita o app em Segurança do \
             Windows → Proteção contra vírus e ameaças → Gerenciar proteção contra \
             ransomware → Permitir um app por meio de Acesso a pastas controladas, \
             ou salve em outra pasta.",
        )
    } else {
        ("Erro ao salvar arquivo", "")
    };

    div()
        .p(px(12.))
        .rounded(px(8.))
        .bg(theme::color_alpha(theme::ROSE_950, 0.5))
        .border_1()
        .border_color(rgb(theme::ROSE_800))
        .text_xs()
        .text_color(rgb(theme::ROSE_300))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(Icon::new(IconName::TriangleAlert).size(px(15.)))
                .child(title),
        )
        .when(!body.is_empty(), |el| el.child(body))
        .child(
            div()
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(format!("{} — {}", err.path, err.detail)),
        )
        .when(err.blocked_by_defender, |el| {
            el.child(
                div().flex().flex_row().child(secondary_btn(
                    "exp-open-defender",
                    "Abrir Proteção contra ransomware",
                    cx.listener(|_, _, _, _| {
                        crate::platform::window_control::open_defender_ransomware_protection();
                    }),
                )),
            )
        })
        .into_any_element()
}

fn error_box(msg: &str) -> AnyElement {
    div()
        .p(px(12.))
        .rounded(px(8.))
        .bg(theme::color_alpha(theme::ROSE_950, 0.5))
        .border_1()
        .border_color(rgb(theme::ROSE_800))
        .text_xs()
        .text_color(rgb(theme::ROSE_300))
        .child(msg.to_string())
        .into_any_element()
}

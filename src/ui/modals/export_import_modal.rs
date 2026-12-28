use chrono::Local;
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement,
    Styled, Window, div, px,
};

use crate::platform::file_dialog;
use crate::platform::window_control::{hwnd_from_window, open_defender_ransomware_protection};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    NoticeKind, action_button, field, modal_backdrop, modal_footer, modal_header, modal_tab,
    modal_tabs, notice, text_input,
};
use crate::ui::theme::{self, Palette};
use crate::ui::toast::ToastKind;
use crate::ui::widgets::{ButtonKind, card, glyph, icon};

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
            && matches!(
                err.kind(),
                ErrorKind::NotFound | ErrorKind::PermissionDenied
            );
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
            TextareaState::new(window, cx).placeholder(r#"{"salt": "...", "data": "..."}"#)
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
    let p = theme::palette(cx);
    let header = modal_header(
        "exp-close",
        None,
        "Backup e exportação",
        "Arquivo criptografado com Argon2id e AES-256-GCM",
        None,
        cx.listener(|this, _, _, cx| {
            this.export_import_modal = None;
            cx.notify();
        }),
        &p,
    );

    let tabs = [
        ("tab-export", "Exportar", ExportImportTab::Export),
        ("tab-import", "Importar", ExportImportTab::Import),
    ]
    .into_iter()
    .map(|(id, label, tab)| {
        modal_tab(
            id,
            label,
            state.tab == tab,
            cx.listener(move |this, _, _, cx| {
                if let Some(m) = &mut this.export_import_modal {
                    m.tab = tab;
                    cx.notify();
                }
            }),
            &p,
        )
    })
    .collect();

    let (content, actions) = match (state.tab, &state.exported_data) {
        (ExportImportTab::Export, Some(data)) => (
            render_exported(state, &p, cx),
            exported_actions(data, &p, cx),
        ),
        (ExportImportTab::Export, None) => (
            render_export_form(state, &p),
            vec![action_button(
                "exp-submit",
                ButtonKind::Accent,
                None,
                if state.is_exporting {
                    "Gerando backup..."
                } else {
                    "Gerar backup"
                },
                state.is_exporting,
                cx.listener(|this, _, _, cx| this.submit_export_backup(cx)),
                &p,
            )],
        ),
        (ExportImportTab::Import, _) => (
            render_import_form(state, &p),
            vec![
                action_button(
                    "imp-submit",
                    ButtonKind::Accent,
                    None,
                    if state.is_importing {
                        "Importando..."
                    } else {
                        "Importar"
                    },
                    state.is_importing,
                    cx.listener(|this, _, _, cx| this.submit_import_backup(cx)),
                    &p,
                ),
                pick_file_button(&p, cx),
            ],
        ),
    };

    let body = div()
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .px(px(24.))
        .pt(px(18.))
        .child(content)
        .into_any_element();
    let footer = modal_footer(
        actions,
        Some(action_button(
            "exp-footer-close",
            ButtonKind::Subtle,
            None,
            "Fechar",
            false,
            cx.listener(|this, _, _, cx| {
                this.export_import_modal = None;
                cx.notify();
            }),
            &p,
        )),
    );

    modal_backdrop(
        "exp-backdrop",
        520.,
        cx.listener(|this, _, _, cx| {
            this.export_import_modal = None;
            cx.notify();
        }),
        header,
        Some(modal_tabs(tabs, &p)),
        body,
        footer.into_any_element(),
        &p,
    )
}

fn render_export_form(state: &ExportImportModalState, p: &Palette) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().text_sm().text_color(p.muted).child(
            "Defina uma senha mestra para o arquivo. As senhas das conexões só poderão ser restauradas com ela.",
        ))
        .child(field(
            "Senha mestra",
            text_input(&state.export_password, p).mask_toggle(),
            p,
        ))
        .child(field(
            "Confirmar senha mestra",
            text_input(&state.export_password_confirm, p).mask_toggle(),
            p,
        ))
        .children(
            state
                .export_error
                .as_ref()
                .map(|error| notice(NoticeKind::Error, error.clone(), p)),
        )
        .into_any_element()
}

fn render_exported(
    state: &ExportImportModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .child(notice(
            NoticeKind::Success,
            "Backup gerado e criptografado. Salve o arquivo ou copie o texto.",
            p,
        ))
        .children(state.save_error.as_ref().map(|e| save_error_box(e, p, cx)))
        .child(action_button(
            "exp-reset-btn",
            ButtonKind::Subtle,
            Some(glyph::REFRESH),
            "Fazer outra exportação",
            false,
            cx.listener(|this, _, window, cx| {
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
            }),
            p,
        ))
        .into_any_element()
}

fn exported_actions(data: &str, p: &Palette, cx: &mut Context<RdpManagerApp>) -> Vec<AnyElement> {
    let data_save = data.to_string();
    let data_copy = data.to_string();
    vec![
        action_button(
            "exp-save-file",
            ButtonKind::Accent,
            None,
            "Salvar arquivo",
            false,
            cx.listener(move |_, _, window, cx| {
                let default_name =
                    format!("rdp_backup_{}.rdpbackup", Local::now().format("%Y-%m-%d"));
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
                            app.show_toast("Backup salvo com sucesso!", ToastKind::Success, cx);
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
            p,
        ),
        action_button(
            "exp-copy-text",
            ButtonKind::Standard,
            Some(glyph::COPY),
            "Copiar texto",
            false,
            cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(data_copy.clone()));
                this.show_toast("Backup copiado!", ToastKind::Success, cx);
            }),
            p,
        ),
    ]
}

fn pick_file_button(p: &Palette, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    action_button(
        "imp-pick-file",
        ButtonKind::Standard,
        Some(glyph::FOLDER),
        "Selecionar arquivo",
        false,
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
                                m.import_error = Some(format!("Erro ao ler arquivo: {e}"));
                                cx.notify();
                            }
                        }
                    });
                });
            })
            .detach();
        }),
        p,
    )
}

fn render_import_form(state: &ExportImportModalState, p: &Palette) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .text_sm()
                .text_color(p.muted)
                .child("Selecione um arquivo .rdpbackup ou .json, ou cole o conteúdo do backup."),
        )
        .child(field(
            "Conteúdo do backup",
            Textarea::new(&state.import_payload)
                .h(px(110.))
                .bg(p.control),
            p,
        ))
        .child(field(
            "Senha mestra usada na exportação",
            text_input(&state.import_password, p).mask_toggle(),
            p,
        ))
        .children(
            state
                .import_error
                .as_ref()
                .map(|error| notice(NoticeKind::Error, error.clone(), p)),
        )
        .children(
            state
                .import_success
                .as_ref()
                .map(|message| notice(NoticeKind::Success, message.clone(), p)),
        )
        .into_any_element()
}

/// Aviso de falha ao gravar o backup. Quando o erro indica bloqueio do Acesso
/// Controlado a Pastas, explica a causa e oferece atalho para a tela do Defender.
fn save_error_box(err: &SaveFileError, p: &Palette, cx: &mut Context<RdpManagerApp>) -> AnyElement {
    let (heading, explanation) = if err.blocked_by_defender {
        (
            "Gravação bloqueada pelo Windows Defender",
            "O Acesso Controlado a Pastas (proteção contra ransomware) impediu o \
             Windows RDP Manager de gravar nesta pasta. Permita o app em Segurança do \
             Windows → Proteção contra vírus e ameaças → Gerenciar proteção contra \
             ransomware → Permitir um app por meio de Acesso a pastas controladas, \
             ou salve em outra pasta.",
        )
    } else {
        ("Erro ao salvar o arquivo", "")
    };

    card(p)
        .w_full()
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .text_sm()
        .child(
            div()
                .pt(px(2.))
                .text_color(p.danger)
                .child(icon(glyph::WARNING, 16.)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
                .when(!explanation.is_empty(), |el| el.child(explanation))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .child(format!("{}: {}", err.path, err.detail)),
                )
                .when(err.blocked_by_defender, |el| {
                    el.child(action_button(
                        "exp-open-defender",
                        ButtonKind::Standard,
                        Some(glyph::SHIELD),
                        "Abrir a proteção contra ransomware",
                        false,
                        cx.listener(|_, _, _, _| open_defender_ransomware_protection()),
                        p,
                    ))
                }),
        )
        .into_any_element()
}

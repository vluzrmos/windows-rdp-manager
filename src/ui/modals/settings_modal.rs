use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::models::{AppSettings, AudioDevice, DEFAULT_RDP_PORT};
use crate::services::audio::AudioDevices;
use crate::services::capture;
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    field_label, input_container, modal_backdrop, modal_header, primary_btn, secondary_btn,
    toggle_card,
};
use crate::ui::theme;

pub struct SettingsModalState {
    pub auto_check_ping: bool,
    pub ping_interval_minutes: u32,
    pub disable_ping_status: bool,
    pub minimize_to_tray_on_connect: bool,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub confirm_before_delete: bool,
    pub always_dock_connections: bool,
    pub audio_output_device: Option<AudioDevice>,
    pub audio_input_device: Option<AudioDevice>,
    /// `None` enquanto os dispositivos são consultados.
    pub audio_devices: Option<AudioDevices>,
    pub auto_check_updates: bool,
    pub auto_update_enabled: bool,
    pub auto_update_in_background: bool,
    pub default_group: Entity<InputState>,
    pub capture_dir: Entity<InputState>,
}

impl SettingsModalState {
    pub fn from_settings(
        settings: &AppSettings,
        window: &mut Window,
        cx: &mut Context<RdpManagerApp>,
    ) -> Self {
        let group_val = if settings.default_group.trim().is_empty() {
            "Geral".to_string()
        } else {
            settings.default_group.clone()
        };
        let default_group = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Geral");
            s.set_value(group_val, window, cx);
            s
        });
        let default_cap_placeholder = capture::default_capture_dir().to_string_lossy().to_string();
        let cap_val = settings.capture_dir.trim().to_string();
        let capture_dir = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(default_cap_placeholder);
            s.set_value(cap_val, window, cx);
            s
        });

        Self {
            auto_check_ping: settings.auto_check_ping,
            ping_interval_minutes: if settings.ping_interval_minutes == 0 {
                5
            } else {
                settings.ping_interval_minutes
            },
            disable_ping_status: settings.disable_ping_status,
            minimize_to_tray_on_connect: settings.minimize_to_tray_on_connect,
            minimize_to_tray: settings.minimize_to_tray,
            close_to_tray: settings.close_to_tray,
            start_with_windows: settings.start_with_windows,
            confirm_before_delete: settings.confirm_before_delete,
            always_dock_connections: settings.always_dock_connections,
            audio_output_device: settings.audio_output_device.clone(),
            audio_input_device: settings.audio_input_device.clone(),
            audio_devices: None,
            auto_check_updates: settings.auto_check_updates,
            auto_update_enabled: settings.auto_update_enabled,
            auto_update_in_background: settings.auto_update_in_background,
            default_group,
            capture_dir,
        }
    }
}

pub fn render_settings_modal(
    state: &SettingsModalState,
    is_checking_updates: bool,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let header = modal_header(
        "sett-close",
        IconName::Settings,
        theme::BLUE_400,
        theme::BLUE_600,
        theme::BLUE_500,
        "Configurações Gerais",
        Some("Ajuste o comportamento do RDP Manager".to_string()),
        None,
        cx.listener(|this, _, _, cx| {
            this.settings_modal = None;
            cx.notify();
        }),
    );

    let intervals: &[(u32, &str)] = &[
        (1, "1 min"),
        (2, "2 min"),
        (5, "5 min"),
        (10, "10 min"),
        (15, "15 min"),
        (30, "30 min"),
        (60, "1 hora"),
    ];

    let body = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        // Conexões
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Conexões"))
                .child(toggle_card(
                    "sett-always-dock",
                    state.always_dock_connections,
                    false,
                    "Sempre abrir conexões encaixadas",
                    "Toda nova conexão abre em aba no app, mesmo que o perfil peça tela cheia ou janela separada",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.always_dock_connections = *checked;
                            cx.notify();
                        }
                    }),
                )),
        )
        // Áudio das sessões
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Áudio das Conexões"))
                .child(audio_device_picker(state, AudioDeviceKind::Output, cx))
                .child(audio_device_picker(state, AudioDeviceKind::Input, cx)),
        )
        // Comportamento e Bandeja
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Comportamento e Bandeja do Sistema"))
                .child(toggle_card(
                    "sett-min-tray",
                    state.minimize_to_tray,
                    false,
                    "Minimizar para a bandeja",
                    "Oculta a janela na área de notificação do Windows ao clicar em minimizar",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.minimize_to_tray = *checked;
                            if !*checked {
                                m.close_to_tray = false;
                            }
                            cx.notify();
                        }
                    }),
                ))
                .child(
                    div().w_full().pl(px(16.)).child(toggle_card(
                        "sett-close-tray",
                        state.minimize_to_tray && state.close_to_tray,
                        !state.minimize_to_tray,
                        "Manter aberto na bandeja ao fechar",
                        if state.minimize_to_tray {
                            "Ao clicar no X da janela, mantém o aplicativo em execução em segundo plano"
                        } else {
                            "Requer \"Minimizar para a bandeja\" ativo"
                        },
                        cx.listener(|this, checked, _, cx| {
                            if let Some(m) = &mut this.settings_modal {
                                m.close_to_tray = *checked;
                                cx.notify();
                            }
                        }),
                    )),
                )
                .child(toggle_card(
                    "sett-autostart",
                    state.start_with_windows,
                    false,
                    "Iniciar com o Windows",
                    "Abre o Windows RDP Manager automaticamente ao ligar o computador",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.start_with_windows = *checked;
                            cx.notify();
                        }
                    }),
                ))
                .child(toggle_card(
                    "sett-min-connect",
                    state.minimize_to_tray_on_connect,
                    false,
                    "Minimizar ao conectar RDP",
                    "Minimiza o gerenciador automaticamente quando o cliente RDP for iniciado",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.minimize_to_tray_on_connect = *checked;
                            cx.notify();
                        }
                    }),
                )),
        )
        // Ping
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Status de Conectividade (Ping)"))
                .child(toggle_card(
                    "sett-disable-ping",
                    state.disable_ping_status,
                    false,
                    "Desativar indicador de status (Ping)",
                    "Oculta a latência/status nos cards e desativa o botão de teste manual. Impede a checagem automática.",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.disable_ping_status = *checked;
                            if *checked {
                                m.auto_check_ping = false;
                            }
                            cx.notify();
                        }
                    }),
                ))
                .child(toggle_card(
                    "sett-auto-ping",
                    !state.disable_ping_status && state.auto_check_ping,
                    state.disable_ping_status,
                    "Verificação automática periódica de status",
                    if state.disable_ping_status {
                        "Desabilitado porque o indicador de status está desativado".to_string()
                    } else {
                        format!("Testa periodicamente a porta RDP ({DEFAULT_RDP_PORT}) de todas as conexões cadastradas")
                    },
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.auto_check_ping = *checked;
                            cx.notify();
                        }
                    }),
                ))
                .when(!state.disable_ping_status && state.auto_check_ping, |el| {
                    el.child(
                        div()
                            .ml(px(16.))
                            .p(px(12.))
                            .rounded(px(8.))
                            .bg(theme::color_alpha(theme::BG_SLATE_900, 0.45))
                            .border_1()
                            .border_color(rgb(theme::BORDER_SLATE_800))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_SLATE_200))
                                    .child("Intervalo entre verificações automáticas"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(6.))
                                    .children(intervals.iter().map(|&(mins, label)| {
                                        let active = state.ping_interval_minutes == mins;
                                        div()
                                            .id(("ping-int", mins))
                                            .px(px(10.))
                                            .py(px(5.))
                                            .rounded(px(6.))
                                            .text_size(px(11.))
                                            .cursor_pointer()
                                            .when(active, |s| {
                                                s.bg(rgb(theme::BLUE_600))
                                                    .text_color(rgb(theme::TEXT_WHITE))
                                            })
                                            .when(!active, |s| {
                                                s.bg(rgb(theme::BG_SLATE_900))
                                                    .border_1()
                                                    .border_color(rgb(theme::BORDER_SLATE_700))
                                                    .text_color(rgb(theme::TEXT_SLATE_300))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(m) = &mut this.settings_modal {
                                                    m.ping_interval_minutes = mins;
                                                    cx.notify();
                                                }
                                            }))
                                            .child(label)
                                    })),
                            ),
                    )
                }),
        )
        // Atualizações
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(field_label("Atualizações (GitHub Releases)"))
                        .child(
                            div()
                                .id("sett-check-updates-now")
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .border_1()
                                .border_color(rgb(theme::BORDER_SLATE_700))
                                .text_size(px(11.))
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(rgb(if is_checking_updates {
                                    theme::TEXT_SLATE_500
                                } else {
                                    theme::BLUE_400
                                }))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.))
                                .when(!is_checking_updates, |s| {
                                    s.cursor_pointer().hover(|h| {
                                        h.bg(rgb(theme::BG_SLATE_700))
                                            .text_color(rgb(theme::TEXT_WHITE))
                                    })
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.check_for_updates(true, cx);
                                }))
                                .child(Icon::new(IconName::RefreshCw).size(px(12.)))
                                .child(if is_checking_updates {
                                    "Verificando..."
                                } else {
                                    "Verificar agora"
                                }),
                        ),
                )
                .child(toggle_card(
                    "sett-auto-check-updates",
                    state.auto_check_updates,
                    false,
                    "Verificação automática de atualizações",
                    "Verifica no GitHub ao iniciar e periodicamente se há uma versão mais recente disponível",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.auto_check_updates = *checked;
                            cx.notify();
                        }
                    }),
                ))
                .child(toggle_card(
                    "sett-auto-update-enabled",
                    state.auto_update_enabled,
                    false,
                    "Atualização automática",
                    "Permite atualizar o aplicativo automaticamente a partir do último release do GitHub",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.auto_update_enabled = *checked;
                            if !*checked {
                                m.auto_update_in_background = false;
                            }
                            cx.notify();
                        }
                    }),
                ))
                .child(
                    div().w_full().pl(px(16.)).child(toggle_card(
                        "sett-auto-update-bg",
                        state.auto_update_enabled && state.auto_update_in_background,
                        !state.auto_update_enabled,
                        "Baixar e atualizar automaticamente em segundo plano",
                        if state.auto_update_enabled {
                            "Baixa e aplica a atualização sozinho sem pedir confirmação (quando desmarcado, notifica e pede confirmação antes de atualizar)"
                        } else {
                            "Requer \"Atualização automática\" ativo"
                        },
                        cx.listener(|this, checked, _, cx| {
                            if let Some(m) = &mut this.settings_modal {
                                m.auto_update_in_background = *checked;
                                cx.notify();
                            }
                        }),
                    )),
                ),
        )
        // Geral
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Geral"))
                .child(toggle_card(
                    "sett-confirm-del",
                    state.confirm_before_delete,
                    false,
                    "Confirmar antes de excluir",
                    "Exibe um diálogo de aviso ao clicar no botão de exclusão",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.confirm_before_delete = *checked;
                            cx.notify();
                        }
                    }),
                )),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(field_label("Grupo Padrão para Novos Perfis"))
                .child(input_container(
                    Input::new(&state.default_group)
                        .appearance(false)
                        .bordered(false)
                        .into_any_element(),
                )),
        )
        // Capturas e Gravações
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(field_label("Diretório de Screenshots e Gravações"))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(input_container(
                            Input::new(&state.capture_dir)
                                .appearance(false)
                                .bordered(false)
                                .into_any_element(),
                        )))
                        .child(
                            div()
                                .id("sett-pick-capture-dir")
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(theme::BG_SLATE_800))
                                .hover(|s| {
                                    s.bg(rgb(theme::BG_SLATE_700))
                                        .text_color(rgb(theme::TEXT_WHITE))
                                })
                                .border_1()
                                .border_color(rgb(theme::BORDER_SLATE_700))
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(rgb(theme::TEXT_SLATE_200))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .flex_shrink_0()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let window_handle = window.window_handle();
                                    let current = this
                                        .settings_modal
                                        .as_ref()
                                        .map(|m| m.capture_dir.read(cx).value().to_string())
                                        .unwrap_or_default();
                                    let start_dir = capture::resolve_capture_dir(&current);
                                    let mut dialog =
                                        rfd::AsyncFileDialog::new().set_parent(window);
                                    if start_dir.is_dir() {
                                        dialog = dialog.set_directory(&start_dir);
                                    }
                                    cx.spawn(async move |this, cx| {
                                        let Some(folder) = dialog.pick_folder().await else {
                                            return;
                                        };
                                        let chosen = folder.path().to_string_lossy().to_string();
                                        let _ = cx.update_window(window_handle, |_, window, cx| {
                                            let _ = this.update(cx, |app, cx| {
                                                if let Some(m) = &mut app.settings_modal {
                                                    m.capture_dir.update(cx, |s, cx| {
                                                        s.set_value(chosen, window, cx)
                                                    });
                                                    cx.notify();
                                                }
                                            });
                                        });
                                    })
                                    .detach();
                                }))
                                .child(Icon::new(IconName::FolderOpen).size(px(14.)))
                                .child("Pasta..."),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child("Screenshots são salvos aqui (PNG) e copiados para a área de transferência. Gravações (.avi) são salvas somente nesta pasta."),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .p(px(12.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::BLUE_950, 0.25))
                .border_1()
                .border_color(theme::color_alpha(theme::BLUE_900, 0.45))
                .flex()
                .flex_row()
                .items_start()
                .gap(px(10.))
                .child(
                    div().flex_shrink_0().mt(px(1.)).child(
                        Icon::new(IconName::Shield)
                            .size(px(16.))
                            .text_color(rgb(theme::BLUE_400)),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::BLUE_300))
                                .child("Segurança de Credenciais"),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_color(rgb(theme::TEXT_SLATE_300))
                                .child("Todas as senhas são armazenadas localmente utilizando a Windows Data Protection API (DPAPI)."),
                        ),
                ),
        )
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
        .gap(px(8.))
        .child(secondary_btn(
            "sett-cancel",
            "Cancelar",
            cx.listener(|this, _, _, cx| {
                this.settings_modal = None;
                cx.notify();
            }),
        ))
        .child(primary_btn(
            "sett-save",
            "Salvar Configurações",
            Some(IconName::Check),
            false,
            cx.listener(|this, _, _, cx| {
                this.submit_save_settings(cx);
            }),
        ))
        .into_any_element();

    modal_backdrop(
        "sett-backdrop",
        512.,
        cx.listener(|this, _, _, cx| {
            this.settings_modal = None;
            cx.notify();
        }),
        header,
        None,
        body,
        footer,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioDeviceKind {
    Output,
    Input,
}

/// Lista de escolha do dispositivo de saída ou do microfone, com "Dispositivo Padrão" no topo.
fn audio_device_picker(
    state: &SettingsModalState,
    kind: AudioDeviceKind,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let (id, icon, title, selected, devices) = match kind {
        AudioDeviceKind::Output => (
            "sett-audio-out",
            IconName::Volume2,
            "Dispositivo de saída",
            &state.audio_output_device,
            state.audio_devices.as_ref().map(|d| &d.outputs),
        ),
        AudioDeviceKind::Input => (
            "sett-audio-in",
            IconName::Mic,
            "Microfone",
            &state.audio_input_device,
            state.audio_devices.as_ref().map(|d| &d.inputs),
        ),
    };

    let current_default = devices.and_then(|list| list.iter().find(|d| d.is_default));
    let mut options: Vec<(Option<AudioDevice>, String)> = vec![(
        None,
        match current_default {
            Some(device) => format!("Dispositivo Padrão — agora: {}", device.name),
            None => "Dispositivo Padrão".to_string(),
        },
    )];
    options.extend(devices.into_iter().flatten().map(|d| {
        let device = AudioDevice {
            id: d.id.clone(),
            name: d.name.clone(),
        };
        (Some(device), d.name.clone())
    }));
    // O escolhido continua visível mesmo desconectado.
    if let Some(device) = selected
        && !options
            .iter()
            .any(|(option, _)| option.as_ref().is_some_and(|o| o.id == device.id))
    {
        let label = if devices.is_some() {
            format!("{} (desconectado: usando o padrão)", device.name)
        } else {
            device.name.clone()
        };
        options.push((Some(device.clone()), label));
    }

    div()
        .w_full()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(theme::color_alpha(theme::BG_SLATE_900, 0.45))
        .border_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_xs()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_SLATE_200))
                .child(Icon::new(icon).size(px(13.)).text_color(rgb(theme::TEXT_SLATE_400)))
                .child(title),
        )
        .children(options.into_iter().enumerate().map(|(index, (option, label))| {
            let active = option.as_ref().map(|d| &d.id) == selected.as_ref().map(|d| &d.id);
            div()
                .id((id, index))
                .w_full()
                .min_w_0()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .border_1()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .text_size(px(11.))
                .cursor_pointer()
                .when(active, |s| {
                    s.bg(theme::color_alpha(theme::BLUE_600, 0.25))
                        .border_color(rgb(theme::BLUE_500))
                        .text_color(rgb(theme::TEXT_WHITE))
                })
                .when(!active, |s| {
                    s.bg(rgb(theme::BG_SLATE_900))
                        .border_color(rgb(theme::BORDER_SLATE_700))
                        .text_color(rgb(theme::TEXT_SLATE_300))
                        .hover(|h| h.border_color(rgb(theme::TEXT_SLATE_500)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(m) = &mut this.settings_modal {
                        match kind {
                            AudioDeviceKind::Output => m.audio_output_device = option.clone(),
                            AudioDeviceKind::Input => m.audio_input_device = option.clone(),
                        }
                        cx.notify();
                    }
                }))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .when(active, |el| {
                    el.child(
                        Icon::new(IconName::Check)
                            .size(px(12.))
                            .flex_shrink_0()
                            .text_color(rgb(theme::BLUE_400)),
                    )
                })
        }))
        .into_any_element()
}

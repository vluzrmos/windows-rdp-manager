use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::models::{AppSettings, DEFAULT_RDP_PORT, LaunchMode};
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
    pub default_group: Entity<InputState>,
    pub default_launch_mode: LaunchMode,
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
            default_group,
            default_launch_mode: settings.default_launch_mode,
        }
    }
}

pub fn render_settings_modal(
    state: &SettingsModalState,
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
        .overflow_y_scrollbar()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        // Launch mode
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Modo de Inicialização Padrão do RDP"))
                .child(launch_mode_card(
                    "sett-mode-embedded",
                    IconName::Monitor,
                    "Cliente Embutido (controle RDP nativo)",
                    Some("Recomendado"),
                    "Abre a sessão em uma janela própria do app, com título personalizado e barra de controles, usando o mesmo motor do mstsc. A senha é entregue diretamente em memória, sem passar pelo Credential Manager.",
                    state.default_launch_mode == LaunchMode::Embedded,
                    cx.listener(|this, _, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.default_launch_mode = LaunchMode::Embedded;
                            cx.notify();
                        }
                    }),
                ))
                .child(launch_mode_card(
                    "sett-mode-direct",
                    IconName::Play,
                    "Linha de Comando Direta (mstsc.exe /v)",
                    None,
                    "Abre a conexão passando os parâmetros diretamente ao executável nativo. Não exibe o aviso de segurança de \"Fornecedor desconhecido\" e autentica com credencial temporária removida ao fechar.",
                    state.default_launch_mode == LaunchMode::Direct,
                    cx.listener(|this, _, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.default_launch_mode = LaunchMode::Direct;
                            cx.notify();
                        }
                    }),
                ))
                .child(launch_mode_card(
                    "sett-mode-rdp",
                    IconName::Folder,
                    "Perfis de Arquivo RDP (.rdp)",
                    None,
                    "Gera um arquivo de configuração temporário em disco. Suporta recursos avançados de redirecionamento (impressoras, unidades específicas), mas o Windows pode exibir alerta de arquivo não assinado.",
                    state.default_launch_mode == LaunchMode::RdpFile,
                    cx.listener(|this, _, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.default_launch_mode = LaunchMode::RdpFile;
                            cx.notify();
                        }
                    }),
                )),
        )
        // Comportamento e Bandeja
        .child(
            div()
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
                    div().pl(px(16.)).child(toggle_card(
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
        // Geral
        .child(
            div()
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
        .child(
            div()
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
                    Icon::new(IconName::Shield)
                        .size(px(16.))
                        .text_color(rgb(theme::BLUE_400)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::BLUE_300))
                                .child("Segurança de Credenciais"),
                        )
                        .child(
                            div()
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

fn launch_mode_card(
    id: &'static str,
    icon: IconName,
    title: &'static str,
    badge: Option<&'static str>,
    desc: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .p(px(12.))
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
        .when(active, |s| {
            s.bg(theme::color_alpha(theme::BLUE_600, 0.12))
                .border_color(rgb(theme::BLUE_500))
        })
        .when(!active, |s| {
            s.bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
                .border_color(rgb(theme::BORDER_SLATE_800))
                .hover(|h| h.border_color(rgb(theme::BORDER_SLATE_700)))
        })
        .on_click(on_click)
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .p(px(6.))
                .rounded(px(8.))
                .bg(rgb(if active {
                    theme::BLUE_500
                } else {
                    theme::BG_SLATE_800
                }))
                .text_color(rgb(if active {
                    theme::TEXT_WHITE
                } else {
                    theme::TEXT_SLATE_400
                }))
                .child(Icon::new(icon).size(px(15.))),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(rgb(theme::TEXT_WHITE))
                                .child(title),
                        )
                        .when_some(badge, |el, b| {
                            el.child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(theme::color_alpha(theme::EMERALD_950, 0.85))
                                    .border_1()
                                    .border_color(theme::color_alpha(theme::EMERALD_800, 0.5))
                                    .text_size(px(10.))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::EMERALD_400))
                                    .child(b),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_SLATE_400))
                        .child(desc),
                ),
        )
        .into_any_element()
}

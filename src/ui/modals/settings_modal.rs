use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Window, div, px,
};

use crate::models::{AppSettings, AudioDevice};
use crate::services::audio::AudioDevices;
use crate::services::capture;
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    action_button, modal_backdrop, modal_footer, modal_header, rows_card, section, select,
    setting_row, text_input, toggle_row, underlined,
};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{ButtonKind, glyph, icon};

const PING_INTERVALS: [(u32, &str); 7] = [
    (1, "1 minuto"),
    (2, "2 minutos"),
    (5, "5 minutos"),
    (10, "10 minutos"),
    (15, "15 minutos"),
    (30, "30 minutos"),
    (60, "1 hora"),
];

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
    let p = theme::palette(cx);
    let header = modal_header(
        "sett-close",
        None,
        "Configurações",
        "Comportamento do RDP Manager",
        None,
        cx.listener(|this, _, _, cx| {
            this.settings_modal = None;
            cx.notify();
        }),
        &p,
    );

    let body = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .px(px(24.))
        .pb(px(20.))
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(connections_section(state, &p, cx))
        .child(section(
            "Áudio das conexões",
            rows_card(
                vec![
                    audio_device_row(state, AudioDeviceKind::Output, &p, cx),
                    audio_device_row(state, AudioDeviceKind::Input, &p, cx),
                ],
                &p,
            ),
        ))
        .child(tray_section(state, &p, cx))
        .child(ping_section(state, &p, cx))
        .child(captures_section(state, &p, cx))
        .child(updates_section(state, is_checking_updates, &p, cx))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .text_xs()
                .text_color(p.muted)
                .child(icon(glyph::LOCK, 14.))
                .child(div().flex_1().min_w_0().child(
                    "As senhas ficam só neste computador, protegidas pela DPAPI do Windows.",
                )),
        )
        .into_any_element();

    let footer = modal_footer(
        vec![action_button(
            "sett-save",
            ButtonKind::Accent,
            None,
            "Salvar",
            false,
            cx.listener(|this, _, _, cx| this.submit_save_settings(cx)),
            &p,
        )],
        Some(action_button(
            "sett-cancel",
            ButtonKind::Subtle,
            None,
            "Cancelar",
            false,
            cx.listener(|this, _, _, cx| {
                this.settings_modal = None;
                cx.notify();
            }),
            &p,
        )),
    )
    .border_t_1()
    .border_color(p.stroke);

    modal_backdrop(
        "sett-backdrop",
        620.,
        cx.listener(|this, _, _, cx| {
            this.settings_modal = None;
            cx.notify();
        }),
        header,
        None,
        body,
        footer.into_any_element(),
        &p,
    )
}

fn connections_section(
    state: &SettingsModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = *p;
    let rows = vec![
        toggle_row(
            "sett-always-dock",
            glyph::DOCK,
            "Sempre abrir conexões encaixadas",
            "Toda conexão nova abre em aba no app, mesmo que o perfil peça tela cheia ou janela separada",
            state.always_dock_connections,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.always_dock_connections = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-confirm-del",
            glyph::DELETE,
            "Confirmar antes de excluir",
            "Pergunta antes de remover uma conexão",
            state.confirm_before_delete,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.confirm_before_delete = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        setting_row(
            glyph::FOLDER,
            "Grupo padrão",
            "Usado nos novos perfis",
            Some(
                div()
                    .w(px(220.))
                    .flex_shrink_0()
                    .child(underlined(text_input(&state.default_group, &p), &p))
                    .into_any_element(),
            ),
            &p,
        )
        .into_any_element(),
    ];
    section("Conexões", rows_card(rows, &p))
}

fn tray_section(
    state: &SettingsModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = *p;
    let rows = vec![
        toggle_row(
            "sett-min-tray",
            glyph::EXIT_FULLSCREEN,
            "Minimizar para a bandeja",
            "Oculta a janela na área de notificação",
            state.minimize_to_tray,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.minimize_to_tray = *checked;
                    m.close_to_tray &= *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-close-tray",
            glyph::RESTORE,
            "Manter aberto na bandeja ao fechar",
            if state.minimize_to_tray {
                "O app continua em segundo plano"
            } else {
                "Requer a opção \"Minimizar para a bandeja\""
            },
            state.minimize_to_tray && state.close_to_tray,
            !state.minimize_to_tray,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.close_to_tray = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-autostart",
            glyph::POWER,
            "Iniciar com o Windows",
            "Abre o app ao ligar o computador",
            state.start_with_windows,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.start_with_windows = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-min-connect",
            glyph::MINIMIZE,
            "Minimizar ao conectar",
            "Minimiza o app quando uma conexão for iniciada",
            state.minimize_to_tray_on_connect,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.minimize_to_tray_on_connect = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
    ];
    section("Bandeja e inicialização", rows_card(rows, &p))
}

fn ping_section(
    state: &SettingsModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = *p;
    let periodic_ping = !state.disable_ping_status && state.auto_check_ping;
    let mut rows = vec![
        toggle_row(
            "sett-show-ping",
            glyph::NETWORK,
            "Mostrar o status das conexões",
            "Exibe a latência e se o servidor está online",
            !state.disable_ping_status,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.disable_ping_status = !*checked;
                    m.auto_check_ping &= *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-auto-ping",
            glyph::CLOCK,
            "Verificar o status periodicamente",
            if state.disable_ping_status {
                "Requer a opção \"Mostrar o status das conexões\""
            } else {
                "Testa a porta RDP de todas as conexões cadastradas"
            },
            periodic_ping,
            state.disable_ping_status,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.auto_check_ping = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
    ];
    if periodic_ping {
        let selected = PING_INTERVALS
            .iter()
            .position(|(minutes, _)| *minutes == state.ping_interval_minutes)
            .unwrap_or(2);
        rows.push(
            setting_row(
                glyph::TIMER,
                "Intervalo entre verificações",
                "",
                Some(select(
                    "sett-ping-interval",
                    150.,
                    PING_INTERVALS
                        .iter()
                        .map(|(_, label)| (*label).into())
                        .collect(),
                    selected,
                    cx.listener(|this, index: &usize, _, cx| {
                        if let Some(m) = &mut this.settings_modal {
                            m.ping_interval_minutes = PING_INTERVALS[*index].0;
                            cx.notify();
                        }
                    }),
                    &p,
                )),
                &p,
            )
            .into_any_element(),
        );
    }
    section("Status das conexões", rows_card(rows, &p))
}

fn updates_section(
    state: &SettingsModalState,
    is_checking: bool,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = *p;
    let rows = vec![
        toggle_row(
            "sett-auto-check-updates",
            glyph::SYNC,
            "Procurar atualizações automaticamente",
            "Ao iniciar e periodicamente, no GitHub",
            state.auto_check_updates,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.auto_check_updates = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-auto-update-enabled",
            glyph::DOWNLOAD,
            "Atualização automática",
            "Permite atualizar o app a partir da última versão publicada",
            state.auto_update_enabled,
            false,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.auto_update_enabled = *checked;
                    m.auto_update_in_background &= *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        toggle_row(
            "sett-auto-update-bg",
            glyph::TIMER,
            "Atualizar em segundo plano",
            if state.auto_update_enabled {
                "Baixa e instala sem pedir confirmação"
            } else {
                "Requer a opção \"Atualização automática\""
            },
            state.auto_update_enabled && state.auto_update_in_background,
            !state.auto_update_enabled,
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    m.auto_update_in_background = *checked;
                    cx.notify();
                }
            }),
            &p,
        ),
        setting_row(
            glyph::REFRESH,
            "Procurar agora",
            "",
            Some(action_button(
                "sett-check-updates-now",
                ButtonKind::Standard,
                None,
                if is_checking {
                    "Verificando..."
                } else {
                    "Verificar"
                },
                is_checking,
                cx.listener(|this, _, _, cx| this.check_for_updates(true, cx)),
                &p,
            )),
            &p,
        )
        .into_any_element(),
    ];
    section("Atualizações", rows_card(rows, &p))
}

fn captures_section(
    state: &SettingsModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let choose = action_button(
        "sett-pick-capture-dir",
        ButtonKind::Standard,
        None,
        "Escolher...",
        false,
        cx.listener(|this, _, window, cx| {
            let window_handle = window.window_handle();
            let current = this
                .settings_modal
                .as_ref()
                .map(|m| m.capture_dir.read(cx).value().to_string())
                .unwrap_or_default();
            let start_dir = capture::resolve_capture_dir(&current);
            let mut dialog = rfd::AsyncFileDialog::new().set_parent(window);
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
                            m.capture_dir
                                .update(cx, |s, cx| s.set_value(chosen, window, cx));
                            cx.notify();
                        }
                    });
                });
            })
            .detach();
        }),
        p,
    );
    let row = div()
        .child(setting_row(
            glyph::CAMERA,
            "Pasta de capturas e gravações",
            "As capturas (PNG) também vão para a área de transferência. As gravações (AVI) ficam só na pasta.",
            None,
            p,
        ))
        .child(
            div()
                .pl(px(50.))
                .pr(px(16.))
                .pb(px(14.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(underlined(text_input(&state.capture_dir, p), p)),
                )
                .child(choose),
        )
        .into_any_element();
    section("Capturas", rows_card(vec![row], p))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioDeviceKind {
    Output,
    Input,
}

/// Escolha do dispositivo de saída ou do microfone, com "Dispositivo padrão" no topo.
fn audio_device_row(
    state: &SettingsModalState,
    kind: AudioDeviceKind,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let (id, glyph, heading, chosen, devices) = match kind {
        AudioDeviceKind::Output => (
            "sett-audio-out",
            glyph::VOLUME_HIGH,
            "Dispositivo de saída",
            &state.audio_output_device,
            state.audio_devices.as_ref().map(|d| &d.outputs),
        ),
        AudioDeviceKind::Input => (
            "sett-audio-in",
            glyph::MIC,
            "Microfone",
            &state.audio_input_device,
            state.audio_devices.as_ref().map(|d| &d.inputs),
        ),
    };

    let default_label = match devices.and_then(|list| list.iter().find(|d| d.is_default)) {
        Some(device) => format!("Dispositivo padrão ({})", device.name),
        None => "Dispositivo padrão".to_string(),
    };
    let mut options: Vec<(Option<AudioDevice>, SharedString)> = vec![(None, default_label.into())];
    options.extend(devices.into_iter().flatten().map(|d| {
        let device = AudioDevice {
            id: d.id.clone(),
            name: d.name.clone(),
        };
        (Some(device), d.name.clone().into())
    }));
    // O escolhido continua visível mesmo desconectado.
    if let Some(device) = chosen
        && !options
            .iter()
            .any(|(option, _)| option.as_ref().is_some_and(|o| o.id == device.id))
    {
        let label = if devices.is_some() {
            format!("{} (desconectado: usando o padrão)", device.name)
        } else {
            device.name.clone()
        };
        options.push((Some(device.clone()), label.into()));
    }
    let selected = options
        .iter()
        .position(|(option, _)| option.as_ref().map(|d| &d.id) == chosen.as_ref().map(|d| &d.id))
        .unwrap_or(0);
    let (values, labels): (Vec<_>, Vec<_>) = options.into_iter().unzip();

    setting_row(
        glyph,
        heading,
        "",
        Some(select(
            id,
            280.,
            labels,
            selected,
            cx.listener(move |this, index: &usize, _, cx| {
                if let Some(m) = &mut this.settings_modal {
                    let device = values[*index].clone();
                    match kind {
                        AudioDeviceKind::Output => m.audio_output_device = device,
                        AudioDeviceKind::Input => m.audio_input_device = device,
                    }
                    cx.notify();
                }
            }),
            p,
        )),
        p,
    )
    .into_any_element()
}

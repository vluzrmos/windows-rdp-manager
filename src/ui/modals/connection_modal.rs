use std::collections::BTreeSet;

use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, ElementId, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Toggled,
    Window, div, px,
};

use crate::models::{
    AutoConnectMode, DEFAULT_RDP_PORT, PingResult, RdpConnection, RdpDisplayConfig, RdpExperience,
    RdpGateway, RdpLocalResources, ScalingMode, ScreenMode,
};
use crate::services::device_redirection::{local_drives, selected_drives, toggle_drive};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    NoticeKind, action_button, field, modal_backdrop, modal_footer, modal_header, modal_tab,
    modal_tabs, notice, radio_card, rows_card, section, select, setting_row, text_input,
    toggle_row,
};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, button, card, glyph, icon, icon_button, status,
};

const RESOLUTIONS: [(&str, &str); 6] = [
    ("1280x720", "1280 × 720 (HD)"),
    ("1366x768", "1366 × 768"),
    ("1600x900", "1600 × 900"),
    ("1920x1080", "1920 × 1080 (Full HD)"),
    ("2560x1440", "2560 × 1440 (QHD)"),
    ("3840x2160", "3840 × 2160 (4K)"),
];
const COLOR_DEPTHS: [(u8, &str); 4] = [
    (32, "32 bits (recomendado)"),
    (24, "24 bits"),
    (16, "16 bits (mais rápido)"),
    (15, "15 bits"),
];
const AUDIO_MODES: [(u8, &str); 3] = [
    (0, "Neste computador"),
    (1, "No computador remoto"),
    (2, "Não reproduzir"),
];
const CONNECTION_TYPES: [(u8, &str); 4] = [
    (7, "Detectar (recomendado)"),
    (6, "Rede local (LAN)"),
    (5, "Banda larga"),
    (2, "Banda larga lenta"),
];
const AUTO_CONNECT_MODES: [(AutoConnectMode, &str); 4] = [
    (AutoConnectMode::ProfileDefault, "Padrão do perfil"),
    (AutoConnectMode::Tab, "Em aba no app"),
    (AutoConnectMode::Fullscreen, "Tela cheia"),
    (AutoConnectMode::Detached, "Janela separada"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionTab {
    General,
    Display,
    Resources,
    Experience,
}

pub struct ConnectionModalState {
    pub editing_id: Option<String>,
    pub is_duplicating: bool,
    pub has_saved_password: bool,
    pub existing_encrypted_password: Option<String>,
    pub created_at: u64,
    pub last_connected_at: Option<u64>,

    pub active_tab: ConnectionTab,
    pub is_favorite: bool,
    pub is_inactive: bool,

    // General
    pub name_input: Entity<InputState>,
    pub group: String,
    pub existing_groups: Vec<String>,
    pub is_new_group: bool,
    pub custom_group_input: Entity<InputState>,
    pub host_input: Entity<InputState>,
    pub port_input: Entity<InputState>,
    pub username_input: Entity<InputState>,
    pub domain_input: Entity<InputState>,
    pub password_input: Entity<InputState>,
    pub tags_input: Entity<InputState>,
    pub notes_input: Entity<TextareaState>,
    pub validation_error: Option<String>,

    // Inline ping
    pub ping_testing: bool,
    pub ping_result: Option<PingResult>,

    // Display
    pub screen_mode: ScreenMode,
    pub custom_resolution: String,
    pub scaling_mode: ScalingMode,
    pub use_multimon: bool,
    pub color_depth: u8,

    // Resources
    pub redirect_clipboard: bool,
    pub redirect_drives: bool,
    pub redirect_printers: bool,
    pub drives_to_redirect: Option<Vec<String>>,
    pub audio_mode: u8,
    pub audio_capture: bool,

    // Experience & Gateway & AutoConnect
    pub connection_type: u8,
    pub enable_wallpaper: bool,
    pub enable_font_smoothing: bool,
    pub enable_desktop_composition: bool,
    pub enable_theme: bool,
    pub admin_console: bool,
    pub enable_gateway: bool,
    pub gateway_hostname_input: Entity<InputState>,
    pub gateway_username_input: Entity<InputState>,
    pub auto_connect: bool,
    pub auto_connect_mode: AutoConnectMode,
}

impl ConnectionModalState {
    pub fn new(
        initial: Option<&RdpConnection>,
        existing_groups: Vec<String>,
        default_group: &str,
        window: &mut Window,
        cx: &mut Context<RdpManagerApp>,
    ) -> Self {
        let is_editing = initial.is_some_and(|c| !c.id.is_empty());
        let is_duplicating = initial.is_some_and(|c| c.id.is_empty());
        let has_saved_password = initial.is_some_and(|c| c.has_password.unwrap_or(false));

        let init_name = initial.map(|c| c.name.as_str()).unwrap_or("");
        let init_group = initial
            .map(|c| c.effective_group().to_string())
            .unwrap_or_else(|| {
                if default_group.trim().is_empty() {
                    "Geral".to_string()
                } else {
                    default_group.to_string()
                }
            });
        let init_host = initial.map(|c| c.host.as_str()).unwrap_or("");
        let init_port = initial
            .map(|c| c.effective_port())
            .unwrap_or(DEFAULT_RDP_PORT)
            .to_string();
        let init_user = initial.map(|c| c.username.as_str()).unwrap_or("");
        let init_domain = initial.and_then(|c| c.domain.as_deref()).unwrap_or("");
        let init_tags = initial.map(|c| c.tags.join(", ")).unwrap_or_default();
        let init_notes = initial.and_then(|c| c.notes.as_deref()).unwrap_or("");
        let init_gw_host = initial
            .and_then(|c| c.gateway.as_ref())
            .map(|g| g.hostname.as_str())
            .unwrap_or("");
        let init_gw_user = initial
            .and_then(|c| c.gateway.as_ref())
            .and_then(|g| g.username.as_deref())
            .unwrap_or("");

        let pwd_placeholder = if is_editing && has_saved_password {
            "Deixe em branco para manter a senha atual"
        } else {
            "Digite a senha do usuário"
        };

        let make_input =
            |val: &str, ph: &'static str, window: &mut Window, cx: &mut Context<RdpManagerApp>| {
                let v = val.to_string();
                cx.new(|cx| {
                    let mut s = InputState::new(window, cx).placeholder(ph);
                    if !v.is_empty() {
                        s.set_value(v, window, cx);
                    }
                    s
                })
            };

        let name_input = make_input(init_name, "Ex.: Servidor de aplicações", window, cx);
        let custom_group_input = make_input("", "Nome do novo grupo", window, cx);
        let host_input = make_input(
            init_host,
            "Ex.: 192.168.1.100 ou rdp.empresa.com",
            window,
            cx,
        );
        let port_input = make_input(&init_port, "3389", window, cx);
        let username_input = make_input(init_user, "Ex.: administrador", window, cx);
        let domain_input = make_input(init_domain, "Ex.: MEUDOMINIO", window, cx);
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pwd_placeholder)
                .masked(true)
        });
        let tags_input = make_input(&init_tags, "Ex.: sql, producao, windows2022", window, cx);
        let notes_val = init_notes.to_string();
        let notes_input = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .placeholder("Informações adicionais, finalidade da máquina, contatos...");
            if !notes_val.is_empty() {
                s.set_value(notes_val, window, cx);
            }
            s
        });
        let gateway_hostname_input = make_input(init_gw_host, "gateway.empresa.com", window, cx);
        let gateway_username_input = make_input(
            init_gw_user,
            "Deixe vazio para usar o mesmo usuário RDP",
            window,
            cx,
        );

        let custom_res = initial
            .and_then(|c| match (c.display.width, c.display.height) {
                (Some(w), Some(h)) => Some(format!("{w}x{h}")),
                _ => None,
            })
            .unwrap_or_else(|| "1920x1080".to_string());

        let mut all_groups: BTreeSet<String> = ["Geral", "Produção", "Homologação", "Infra"]
            .into_iter()
            .map(String::from)
            .collect();
        for g in existing_groups {
            all_groups.insert(g);
        }
        all_groups.insert(init_group.clone());

        Self {
            editing_id: initial.and_then(|c| (!c.id.is_empty()).then(|| c.id.clone())),
            is_duplicating,
            has_saved_password,
            existing_encrypted_password: initial.and_then(|c| c.encrypted_password.clone()),
            created_at: initial.map(|c| c.created_at).unwrap_or(0),
            last_connected_at: initial.and_then(|c| c.last_connected_at),

            active_tab: ConnectionTab::General,
            is_favorite: initial.is_some_and(|c| c.is_favorite),
            is_inactive: initial.is_some_and(|c| c.is_inactive),

            name_input,
            group: init_group,
            existing_groups: all_groups.into_iter().collect(),
            is_new_group: false,
            custom_group_input,
            host_input,
            port_input,
            username_input,
            domain_input,
            password_input,
            tags_input,
            notes_input,
            validation_error: None,

            ping_testing: false,
            ping_result: None,

            screen_mode: initial
                .map(|c| c.display.screen_mode)
                .unwrap_or(ScreenMode::Fullscreen),
            custom_resolution: custom_res,
            scaling_mode: initial
                .map(|c| c.display.effective_scaling_mode())
                .unwrap_or_default(),
            use_multimon: initial.map(|c| c.display.use_multimon).unwrap_or(false),
            color_depth: initial.and_then(|c| c.display.color_depth).unwrap_or(32),

            redirect_clipboard: initial
                .map(|c| c.resources.redirect_clipboard)
                .unwrap_or(true),
            redirect_drives: initial
                .map(|c| c.resources.redirect_drives)
                .unwrap_or(false),
            redirect_printers: initial
                .map(|c| c.resources.redirect_printers)
                .unwrap_or(false),
            drives_to_redirect: initial.and_then(|c| c.resources.drives_to_redirect.clone()),
            audio_mode: initial.map(|c| c.resources.audio_mode).unwrap_or(0),
            audio_capture: initial.map(|c| c.resources.audio_capture).unwrap_or(false),

            connection_type: initial.map(|c| c.experience.connection_type).unwrap_or(7),
            enable_wallpaper: initial
                .map(|c| c.experience.enable_wallpaper)
                .unwrap_or(true),
            enable_font_smoothing: initial
                .map(|c| c.experience.enable_font_smoothing)
                .unwrap_or(true),
            enable_desktop_composition: initial
                .map(|c| c.experience.enable_desktop_composition)
                .unwrap_or(true),
            enable_theme: initial.map(|c| c.experience.enable_theme).unwrap_or(true),
            admin_console: initial.map(|c| c.experience.admin_console).unwrap_or(false),

            enable_gateway: initial
                .and_then(|c| c.gateway.as_ref())
                .is_some_and(|g| g.enabled),
            gateway_hostname_input,
            gateway_username_input,
            auto_connect: initial.is_some_and(|c| c.auto_connect),
            auto_connect_mode: initial
                .map(|c| c.auto_connect_mode)
                .unwrap_or(AutoConnectMode::ProfileDefault),
        }
    }

    pub fn build_connection(&self, cx: &gpui_kit::App) -> Result<RdpConnection, String> {
        let name = self.name_input.read(cx).value().trim().to_string();
        let host = self.host_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return Err("Informe o nome da conexão.".to_string());
        }
        if host.is_empty() {
            return Err("Informe o host ou endereço IP.".to_string());
        }

        let port = self
            .port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_RDP_PORT);

        let group = if self.is_new_group {
            let custom = self.custom_group_input.read(cx).value().trim().to_string();
            if custom.is_empty() {
                "Geral".to_string()
            } else {
                custom
            }
        } else {
            self.group.clone()
        };

        let plain_pwd = self.password_input.read(cx).value().to_string();
        let (password, encrypted_password) = if !plain_pwd.is_empty() {
            (Some(plain_pwd), None)
        } else {
            (None, self.existing_encrypted_password.clone())
        };

        let (width, height) = if self.screen_mode == ScreenMode::Custom {
            let mut parts = self.custom_resolution.split('x');
            let w = parts.next().and_then(|s| s.parse::<u32>().ok());
            let h = parts.next().and_then(|s| s.parse::<u32>().ok());
            (w, h)
        } else {
            (None, None)
        };

        let tags: Vec<String> = self
            .tags_input
            .read(cx)
            .value()
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();

        let domain = {
            let d = self.domain_input.read(cx).value().trim().to_string();
            (!d.is_empty()).then_some(d)
        };
        let notes = {
            let n = self.notes_input.read(cx).value().trim().to_string();
            (!n.is_empty()).then_some(n)
        };
        let gateway = if self.enable_gateway {
            let gw_host = self
                .gateway_hostname_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let gw_user = {
                let u = self
                    .gateway_username_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                (!u.is_empty()).then_some(u)
            };
            Some(RdpGateway {
                enabled: true,
                hostname: gw_host,
                username: gw_user,
                usage_method: 1,
            })
        } else {
            None
        };

        Ok(RdpConnection {
            id: self.editing_id.clone().unwrap_or_default(),
            name,
            group,
            host,
            port,
            username: self.username_input.read(cx).value().trim().to_string(),
            domain,
            encrypted_password,
            password,
            has_password: None,
            notes,
            tags,
            is_favorite: self.is_favorite,
            is_inactive: self.is_inactive,
            created_at: self.created_at,
            updated_at: 0,
            last_connected_at: self.last_connected_at,
            display: RdpDisplayConfig {
                screen_mode: self.screen_mode,
                width,
                height,
                smart_sizing: self.scaling_mode != ScalingMode::RealScale,
                scaling_mode: Some(self.scaling_mode),
                use_multimon: self.use_multimon,
                color_depth: Some(self.color_depth),
            },
            resources: RdpLocalResources {
                redirect_clipboard: self.redirect_clipboard,
                redirect_printers: self.redirect_printers,
                redirect_drives: self.redirect_drives,
                drives_to_redirect: self.drives_to_redirect.clone(),
                audio_mode: self.audio_mode,
                audio_capture: self.audio_capture,
            },
            experience: RdpExperience {
                connection_type: self.connection_type,
                enable_wallpaper: self.enable_wallpaper,
                enable_font_smoothing: self.enable_font_smoothing,
                enable_desktop_composition: self.enable_desktop_composition,
                enable_theme: self.enable_theme,
                admin_console: self.admin_console,
            },
            gateway,
            auto_connect: self.auto_connect,
            auto_connect_mode: self.auto_connect_mode,
        })
    }
}

fn labels<T>(options: &[(T, &'static str)]) -> Vec<SharedString> {
    options.iter().map(|(_, label)| (*label).into()).collect()
}

fn position<T: PartialEq>(options: &[(T, &'static str)], value: &T) -> usize {
    options
        .iter()
        .position(|(option, _)| option == value)
        .unwrap_or(0)
}

/// Altera o formulário aberto em resposta a um controle.
fn update<E>(
    cx: &mut Context<RdpManagerApp>,
    change: impl Fn(&mut ConnectionModalState, &E) + 'static,
) -> impl Fn(&E, &mut Window, &mut App) + 'static {
    cx.listener(move |this, event: &E, _, cx| {
        if let Some(modal) = &mut this.connection_modal {
            change(modal, event);
            cx.notify();
        }
    })
}

pub fn render_connection_modal(
    state: &ConnectionModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let p = theme::palette(cx);
    let is_editing = state.editing_id.is_some();
    let (heading, subtitle) = if is_editing {
        (
            "Editar conexão",
            state.name_input.read(cx).value().to_string(),
        )
    } else if state.is_duplicating {
        (
            "Duplicar conexão",
            "Ajuste os dados da cópia antes de criar".to_string(),
        )
    } else {
        (
            "Nova conexão",
            "Informe o servidor e as credenciais".to_string(),
        )
    };

    let is_favorite = state.is_favorite;
    let favorite = icon_button(
        "conn-modal-fav",
        ButtonKind::Subtle,
        if is_favorite {
            glyph::STAR_FILLED
        } else {
            glyph::STAR
        },
        CONTROL_HEIGHT,
        &p,
    )
    .when(is_favorite, |el| el.text_color(p.star))
    .tooltip(move |window, cx| {
        Tooltip::new(if is_favorite {
            "Remover dos favoritos"
        } else {
            "Adicionar aos favoritos"
        })
        .build(window, cx)
    })
    .on_click(update(cx, |m, _| m.is_favorite = !m.is_favorite))
    .into_any_element();

    let header = modal_header(
        "conn-modal-close",
        None,
        heading,
        subtitle,
        Some(favorite),
        cx.listener(|this, _, _, cx| {
            this.connection_modal = None;
            cx.notify();
        }),
        &p,
    );

    let tabs = [
        ("ctab-general", "Geral", ConnectionTab::General),
        ("ctab-display", "Tela", ConnectionTab::Display),
        ("ctab-resources", "Recursos", ConnectionTab::Resources),
        ("ctab-experience", "Avançado", ConnectionTab::Experience),
    ]
    .into_iter()
    .map(|(id, label, tab)| {
        modal_tab(
            id,
            label,
            state.active_tab == tab,
            update(cx, move |m, _| m.active_tab = tab),
            &p,
        )
    })
    .collect();

    let content = match state.active_tab {
        ConnectionTab::General => render_general_tab(state, is_editing, &p, cx),
        ConnectionTab::Display => render_display_tab(state, &p, cx),
        ConnectionTab::Resources => render_resources_tab(state, &p, cx),
        ConnectionTab::Experience => render_experience_tab(state, &p, cx),
    };
    let body = div()
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .px(px(24.))
        .py(px(18.))
        .child(content)
        .into_any_element();

    let host_empty = state.host_input.read(cx).value().trim().is_empty();
    let footer = modal_footer(
        vec![
            action_button(
                "conn-modal-save",
                ButtonKind::Accent,
                None,
                if is_editing {
                    "Salvar alterações"
                } else {
                    "Criar conexão"
                },
                false,
                cx.listener(|this, _, _, cx| this.submit_save_connection(cx)),
                &p,
            ),
            action_button(
                "conn-modal-test-ping",
                ButtonKind::Standard,
                Some(glyph::TEST),
                if state.ping_testing {
                    "Testando..."
                } else {
                    "Testar porta"
                },
                state.ping_testing || host_empty,
                cx.listener(|this, _, _, cx| this.test_modal_ping(cx)),
                &p,
            ),
        ],
        Some(action_button(
            "conn-modal-cancel",
            ButtonKind::Subtle,
            None,
            "Cancelar",
            false,
            cx.listener(|this, _, _, cx| {
                this.connection_modal = None;
                cx.notify();
            }),
            &p,
        )),
    );
    // Fora da área de rolagem, para o resultado aparecer em qualquer aba.
    let messages = div()
        .flex_shrink_0()
        .border_t_1()
        .border_color(p.stroke)
        .when_some(state.validation_error.as_ref(), |el, error| {
            el.child(div().px(px(24.)).pt(px(16.)).child(notice(
                NoticeKind::Error,
                error.clone(),
                &p,
            )))
        })
        .when_some(state.ping_result.as_ref(), |el, result| {
            el.child(
                div()
                    .px(px(24.))
                    .pt(px(16.))
                    .child(ping_status(state, result, &p, cx)),
            )
        })
        .child(footer)
        .into_any_element();

    modal_backdrop(
        "conn-modal-backdrop",
        640.,
        cx.listener(|this, _, _, cx| {
            this.connection_modal = None;
            cx.notify();
        }),
        header,
        Some(modal_tabs(tabs, &p)),
        body,
        messages,
        &p,
    )
}

fn ping_status(
    state: &ConnectionModalState,
    result: &PingResult,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    if !result.online {
        let error = result
            .error
            .clone()
            .unwrap_or_else(|| "Porta inacessível".to_string());
        return status(p.danger, error);
    }
    let port = state
        .port_input
        .read(cx)
        .value()
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&port| port > 0)
        .unwrap_or(DEFAULT_RDP_PORT);
    status(
        p.success,
        format!(
            "Porta {port} aberta ({} ms)",
            result.latency_ms.unwrap_or(0)
        ),
    )
}

fn render_general_tab(
    state: &ConnectionModalState,
    is_editing: bool,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let password_saved =
        is_editing && state.has_saved_password && state.password_input.read(cx).value().is_empty();

    let credentials = card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(icon(glyph::LOCK, 16.))
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Credenciais"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .child("Protegidas pela DPAPI do Windows"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(field("Usuário", text_input(&state.username_input, p), p).flex_1())
                .child(field("Domínio (opcional)", text_input(&state.domain_input, p), p).flex_1()),
        )
        .child(field(
            if password_saved {
                "Senha (já salva)"
            } else {
                "Senha"
            },
            text_input(&state.password_input, p).mask_toggle(),
            p,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(field("Nome", text_input(&state.name_input, p), p).flex_1())
                .child(render_group_field(state, p, cx)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(field("Host ou endereço IP", text_input(&state.host_input, p), p).flex_1())
                .child(
                    field("Porta", text_input(&state.port_input, p), p)
                        .w(px(110.))
                        .flex_shrink_0(),
                ),
        )
        .child(credentials)
        .child(field(
            "Tags, separadas por vírgula",
            text_input(&state.tags_input, p),
            p,
        ))
        .child(field(
            "Observações",
            Textarea::new(&state.notes_input).h(px(72.)).bg(p.control),
            p,
        ))
        .child(rows_card(
            vec![toggle_row(
                "conn-modal-inactive",
                glyph::POWER,
                "Conexão inativa",
                "Oculta o botão Conectar e desativa o status e a conexão automática",
                state.is_inactive,
                false,
                update(cx, |m, checked: &bool| m.is_inactive = *checked),
                p,
            )],
            p,
        ))
        .into_any_element()
}

fn render_group_field(
    state: &ConnectionModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    const WIDTH: f32 = 230.;
    if state.is_new_group {
        return div()
            .w(px(WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(4.))
            .child(field("Novo grupo", text_input(&state.custom_group_input, p), p).flex_1())
            .child(
                icon_button(
                    "grp-cancel-new",
                    ButtonKind::Subtle,
                    glyph::CLEAR,
                    CONTROL_HEIGHT,
                    p,
                )
                .tooltip(|window, cx| Tooltip::new("Escolher um grupo existente").build(window, cx))
                .on_click(update(cx, |m, _| m.is_new_group = false)),
            )
            .into_any_element();
    }

    let selected = state
        .existing_groups
        .iter()
        .position(|group| *group == state.group)
        .unwrap_or(0);
    let options = state
        .existing_groups
        .iter()
        .map(|group| group.clone().into())
        .chain(["Novo grupo...".into()])
        .collect();
    div()
        .w(px(WIDTH))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_sm().child("Grupo"))
        .child(select(
            "conn-group",
            WIDTH,
            options,
            selected,
            update(cx, |m, index: &usize| match m.existing_groups.get(*index) {
                Some(group) => m.group = group.clone(),
                None => m.is_new_group = true,
            }),
            p,
        ))
        .into_any_element()
}

fn render_display_tab(
    state: &ConnectionModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let is_custom = state.screen_mode == ScreenMode::Custom;
    let mut image_rows = Vec::new();
    if is_custom {
        // Um arquivo importado pode ter uma resolução fora da lista.
        let known = RESOLUTIONS
            .iter()
            .position(|(value, _)| *value == state.custom_resolution);
        let mut options = labels(&RESOLUTIONS);
        if known.is_none() {
            options.push(state.custom_resolution.replace('x', " × ").into());
        }
        image_rows.push(
            setting_row(
                glyph::MAXIMIZE,
                "Resolução",
                "",
                Some(select(
                    "disp-resolution",
                    210.,
                    options,
                    known.unwrap_or(RESOLUTIONS.len()),
                    update(cx, |m, index: &usize| {
                        if let Some((value, _)) = RESOLUTIONS.get(*index) {
                            m.custom_resolution = value.to_string();
                        }
                    }),
                    p,
                )),
                p,
            )
            .into_any_element(),
        );
    }
    image_rows.push(
        setting_row(
            glyph::FIT,
            "Escalonamento",
            state.scaling_mode.description(),
            Some(select(
                "disp-scaling",
                210.,
                ScalingMode::ALL.iter().map(|m| m.label().into()).collect(),
                ScalingMode::ALL
                    .iter()
                    .position(|mode| *mode == state.scaling_mode)
                    .unwrap_or(0),
                update(cx, |m, index: &usize| {
                    m.scaling_mode = ScalingMode::ALL[*index];
                }),
                p,
            )),
            p,
        )
        .into_any_element(),
    );
    image_rows.push(toggle_row(
        "disp-multimon",
        glyph::MONITOR,
        "Vários monitores",
        "Estende a sessão por todos os monitores",
        state.use_multimon,
        false,
        update(cx, |m, checked: &bool| m.use_multimon = *checked),
        p,
    ));
    image_rows.push(
        setting_row(
            glyph::COLOR,
            "Profundidade de cor",
            "",
            Some(select(
                "disp-color-depth",
                210.,
                labels(&COLOR_DEPTHS),
                position(&COLOR_DEPTHS, &state.color_depth),
                update(cx, |m, index: &usize| {
                    m.color_depth = COLOR_DEPTHS[*index].0
                }),
                p,
            )),
            p,
        )
        .into_any_element(),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(section(
            "Modo de tela",
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(radio_card(
                    "disp-fs",
                    "Tela cheia",
                    "Ocupa o monitor, com a barra de conexão no topo",
                    state.screen_mode == ScreenMode::Fullscreen,
                    update(cx, |m, _| m.screen_mode = ScreenMode::Fullscreen),
                    p,
                ))
                .child(radio_card(
                    "disp-custom",
                    "Resolução específica",
                    "Abre em janela com tamanho definido",
                    is_custom,
                    update(cx, |m, _| m.screen_mode = ScreenMode::Custom),
                    p,
                ))
                .into_any_element(),
        ))
        .child(section("Imagem", rows_card(image_rows, p)))
        .into_any_element()
}

fn render_resources_tab(
    state: &ConnectionModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let mut shared = vec![
        toggle_row(
            "res-clipboard",
            glyph::CLIPBOARD,
            "Área de transferência",
            "Copia e cola textos e arquivos entre os computadores",
            state.redirect_clipboard,
            false,
            update(cx, |m, checked: &bool| m.redirect_clipboard = *checked),
            p,
        ),
        toggle_row(
            "res-drives",
            glyph::DRIVE,
            "Unidades de disco",
            "O computador remoto pode ler e alterar os arquivos",
            state.redirect_drives,
            false,
            update(cx, |m, checked: &bool| m.redirect_drives = *checked),
            p,
        ),
        toggle_row(
            "res-printers",
            glyph::PRINTER,
            "Impressoras",
            "Imprime neste computador; o remoto precisa ter o mesmo driver",
            state.redirect_printers,
            false,
            update(cx, |m, checked: &bool| m.redirect_printers = *checked),
            p,
        ),
    ];
    if state.redirect_drives {
        // Logo abaixo de "Unidades de disco".
        shared.insert(2, render_drive_choice(state, p, cx));
    }
    let audio = vec![
        setting_row(
            glyph::VOLUME_HIGH,
            "Reproduzir o som",
            "",
            Some(select(
                "res-audio-mode",
                220.,
                labels(&AUDIO_MODES),
                position(&AUDIO_MODES, &state.audio_mode),
                update(cx, |m, index: &usize| m.audio_mode = AUDIO_MODES[*index].0),
                p,
            )),
            p,
        )
        .into_any_element(),
        toggle_row(
            "res-audio-capture",
            glyph::MIC,
            "Microfone",
            "Conecta com o microfone ativado; dá para mudar na barra da conexão",
            state.audio_capture,
            false,
            update(cx, |m, checked: &bool| m.audio_capture = *checked),
            p,
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(section("Compartilhar com o remoto", rows_card(shared, p)))
        .child(section("Áudio", rows_card(audio, p)))
        .into_any_element()
}

/// Escolha das unidades: todas ou só as marcadas.
fn render_drive_choice(
    state: &ConnectionModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let selected = selected_drives(state.drives_to_redirect.as_deref());
    let chip = |id: ElementId, label: String, checked: bool| {
        let kind = if checked {
            ButtonKind::Tonal
        } else {
            ButtonKind::Standard
        };
        button(
            id,
            kind,
            checked.then_some(glyph::CHECK),
            label.clone(),
            28.,
            p,
        )
        .debug_selector(|| format!("drive-{label}"))
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
    };
    // Uma unidade escolhida continua na lista mesmo desconectada, para poder ser retirada.
    let mut letters = local_drives();
    letters.extend(selected.iter().flatten());

    div()
        .w_full()
        // Alinha com o texto das linhas acima, depois do ícone.
        .pl(px(50.))
        .pr(px(16.))
        .py(px(10.))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(8.))
        .child(
            chip("res-drive-all".into(), "Todas".into(), selected.is_none())
                .on_click(update(cx, |m, _| m.drives_to_redirect = None)),
        )
        .children(letters.into_iter().map(|letter| {
            let checked = selected.as_ref().is_some_and(|s| s.contains(&letter));
            chip(
                ("res-drive", letter as u32).into(),
                format!("{letter}:"),
                checked,
            )
            .on_click(update(cx, move |m, _| {
                let drives = toggle_drive(m.drives_to_redirect.as_deref(), letter);
                // Sem nenhuma unidade, a opção deixa de ter efeito: desativa em vez de
                // voltar a compartilhar todas.
                m.redirect_drives = !drives.is_empty();
                m.drives_to_redirect = m.redirect_drives.then_some(drives);
            }))
        }))
        .into_any_element()
}

fn render_experience_tab(
    state: &ConnectionModalState,
    p: &Palette,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let network = vec![
        setting_row(
            glyph::NETWORK,
            "Velocidade da conexão",
            "",
            Some(select(
                "exp-connection-type",
                220.,
                labels(&CONNECTION_TYPES),
                position(&CONNECTION_TYPES, &state.connection_type),
                update(cx, |m, index: &usize| {
                    m.connection_type = CONNECTION_TYPES[*index].0
                }),
                p,
            )),
            p,
        )
        .into_any_element(),
        toggle_row(
            "exp-admin-console",
            glyph::SHIELD,
            "Sessão de administrador (/admin)",
            "Conecta na sessão de console do servidor",
            state.admin_console,
            false,
            update(cx, |m, checked: &bool| m.admin_console = *checked),
            p,
        ),
    ];

    let mut startup = vec![toggle_row(
        "exp-auto-connect",
        glyph::PLAY,
        "Conectar ao iniciar",
        "Abre esta conexão quando o app for iniciado",
        state.auto_connect,
        false,
        update(cx, |m, checked: &bool| m.auto_connect = *checked),
        p,
    )];
    if state.auto_connect {
        startup.push(
            setting_row(
                glyph::OPEN_WINDOW,
                "Abrir como",
                "",
                Some(select(
                    "exp-auto-connect-mode",
                    220.,
                    labels(&AUTO_CONNECT_MODES),
                    position(&AUTO_CONNECT_MODES, &state.auto_connect_mode),
                    update(cx, |m, index: &usize| {
                        m.auto_connect_mode = AUTO_CONNECT_MODES[*index].0
                    }),
                    p,
                )),
                p,
            )
            .into_any_element(),
        );
    }

    let mut gateway = vec![toggle_row(
        "exp-gateway",
        glyph::SYNC,
        "Usar um gateway (RD Gateway)",
        "Conecta por meio de um servidor da empresa",
        state.enable_gateway,
        false,
        update(cx, |m, checked: &bool| m.enable_gateway = *checked),
        p,
    )];
    if state.enable_gateway {
        gateway.push(
            div()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(field(
                    "Servidor do gateway",
                    text_input(&state.gateway_hostname_input, p),
                    p,
                ))
                .child(field(
                    "Usuário do gateway (opcional)",
                    text_input(&state.gateway_username_input, p),
                    p,
                ))
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(section("Rede", rows_card(network, p)))
        .child(section("Inicialização", rows_card(startup, p)))
        .child(section("Gateway", rows_card(gateway, p)))
        .into_any_element()
}

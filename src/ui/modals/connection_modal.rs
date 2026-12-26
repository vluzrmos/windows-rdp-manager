use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::models::{
    AutoConnectMode, DEFAULT_RDP_PORT, PingResult, RdpConnection, RdpDisplayConfig, RdpExperience,
    RdpGateway, RdpLocalResources, ScalingMode, ScreenMode,
};
use crate::ui::app::RdpManagerApp;
use crate::ui::modals::{
    field_label, input_container, modal_backdrop, modal_header, primary_btn, secondary_btn,
    toggle_card,
};
use crate::ui::theme;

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
        let init_domain = initial
            .and_then(|c| c.domain.as_deref())
            .unwrap_or("");
        let init_tags = initial
            .map(|c| c.tags.join(", "))
            .unwrap_or_default();
        let init_notes = initial
            .and_then(|c| c.notes.as_deref())
            .unwrap_or("");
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

        let make_input = |val: &str, ph: &'static str, window: &mut Window, cx: &mut Context<RdpManagerApp>| {
            let v = val.to_string();
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(ph);
                if !v.is_empty() {
                    s.set_value(v, window, cx);
                }
                s
            })
        };

        let name_input = make_input(init_name, "Ex: Servidor de Aplicações", window, cx);
        let custom_group_input = make_input("", "Nome do novo grupo", window, cx);
        let host_input = make_input(init_host, "ex: 192.168.1.100 ou rdp.empresa.com", window, cx);
        let port_input = make_input(&init_port, "3389", window, cx);
        let username_input = make_input(init_user, "Administrador ou user", window, cx);
        let domain_input = make_input(init_domain, "Ex: WORKGROUP ou MEUDOMINIO", window, cx);
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pwd_placeholder)
                .masked(true)
        });
        let tags_input = make_input(&init_tags, "ex: sql, producao, windows2022", window, cx);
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
            color_depth: initial
                .and_then(|c| c.display.color_depth)
                .unwrap_or(32),

            redirect_clipboard: initial
                .map(|c| c.resources.redirect_clipboard)
                .unwrap_or(true),
            redirect_drives: initial.map(|c| c.resources.redirect_drives).unwrap_or(false),
            redirect_printers: initial
                .map(|c| c.resources.redirect_printers)
                .unwrap_or(false),
            drives_to_redirect: initial.and_then(|c| c.resources.drives_to_redirect.clone()),
            audio_mode: initial.map(|c| c.resources.audio_mode).unwrap_or(0),
            audio_capture: initial.map(|c| c.resources.audio_capture).unwrap_or(false),

            connection_type: initial.map(|c| c.experience.connection_type).unwrap_or(7),
            enable_wallpaper: initial.map(|c| c.experience.enable_wallpaper).unwrap_or(true),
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

pub fn render_connection_modal(
    state: &ConnectionModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let is_editing = state.editing_id.is_some();
    let title = if is_editing {
        "Editar Perfil RDP"
    } else if state.is_duplicating {
        "Duplicar Perfil RDP"
    } else {
        "Nova Conexão RDP"
    };
    let subtitle = if state.is_duplicating {
        "Ajuste os dados da cópia antes de criar o novo perfil"
    } else {
        "Configure os parâmetros de sessão para o cliente nativo do Windows"
    };

    let is_fav = state.is_favorite;
    let fav_btn = div()
        .id("conn-modal-fav")
        .p(px(6.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(is_fav, |s| {
            s.bg(theme::color_alpha(theme::AMBER_400, 0.12))
                .text_color(rgb(theme::AMBER_400))
        })
        .when(!is_fav, |s| {
            s.text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.text_color(rgb(theme::TEXT_WHITE)))
        })
        .tooltip(move |window, cx| {
            Tooltip::new(if is_fav {
                "Remover dos favoritos"
            } else {
                "Marcar como favorita"
            })
            .build(window, cx)
        })
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(m) = &mut this.connection_modal {
                m.is_favorite = !m.is_favorite;
                cx.notify();
            }
        }))
        .child(Icon::new(IconName::Star).size(px(16.)))
        .into_any_element();

    let header = modal_header(
        "conn-modal-close",
        IconName::Monitor,
        theme::BLUE_400,
        theme::BLUE_600,
        theme::BLUE_500,
        title,
        Some(subtitle.to_string()),
        Some(fav_btn),
        cx.listener(|this, _, _, cx| {
            this.connection_modal = None;
            cx.notify();
        }),
    );

    let tabs = div()
        .flex()
        .flex_row()
        .px(px(24.))
        .border_b_1()
        .border_color(rgb(theme::BORDER_SLATE_800))
        .bg(theme::color_alpha(theme::BG_SLATE_950, 0.4))
        .text_xs()
        .flex_shrink_0()
        .child(conn_tab_btn(
            "ctab-general",
            "Geral & Credenciais",
            state.active_tab == ConnectionTab::General,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.active_tab = ConnectionTab::General;
                    cx.notify();
                }
            }),
        ))
        .child(conn_tab_btn(
            "ctab-display",
            "Exibição & Tela",
            state.active_tab == ConnectionTab::Display,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.active_tab = ConnectionTab::Display;
                    cx.notify();
                }
            }),
        ))
        .child(conn_tab_btn(
            "ctab-resources",
            "Recursos Locais",
            state.active_tab == ConnectionTab::Resources,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.active_tab = ConnectionTab::Resources;
                    cx.notify();
                }
            }),
        ))
        .child(conn_tab_btn(
            "ctab-experience",
            "Rede & Avançado",
            state.active_tab == ConnectionTab::Experience,
            cx.listener(|this, _, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.active_tab = ConnectionTab::Experience;
                    cx.notify();
                }
            }),
        ))
        .into_any_element();

    let tab_body = match state.active_tab {
        ConnectionTab::General => render_general_tab(state, is_editing, cx),
        ConnectionTab::Display => render_display_tab(state, cx),
        ConnectionTab::Resources => render_resources_tab(state, cx),
        ConnectionTab::Experience => render_experience_tab(state, cx),
    };

    let body = div()
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(tab_body)
        .when_some(state.validation_error.as_ref(), |el, err| {
            el.child(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(theme::color_alpha(theme::ROSE_950, 0.55))
                    .border_1()
                    .border_color(rgb(theme::ROSE_800))
                    .text_xs()
                    .text_color(rgb(theme::ROSE_300))
                    .child(err.clone()),
            )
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
        .gap(px(12.))
        .child(secondary_btn(
            "conn-modal-cancel",
            "Cancelar",
            cx.listener(|this, _, _, cx| {
                this.connection_modal = None;
                cx.notify();
            }),
        ))
        .child(primary_btn(
            "conn-modal-save",
            if is_editing {
                "Salvar Alterações"
            } else {
                "Criar Perfil"
            },
            Some(IconName::Check),
            false,
            cx.listener(|this, _, _, cx| {
                this.submit_save_connection(cx);
            }),
        ))
        .into_any_element();

    modal_backdrop(
        "conn-modal-backdrop",
        672.,
        cx.listener(|this, _, _, cx| {
            this.connection_modal = None;
            cx.notify();
        }),
        header,
        Some(tabs),
        body,
        footer,
    )
}

fn conn_tab_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .py(px(12.))
        .px(px(12.))
        .border_b_2()
        .cursor_pointer()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .when(active, |s| {
            s.border_color(rgb(theme::BLUE_500))
                .text_color(rgb(theme::BLUE_400))
        })
        .when(!active, |s| {
            s.border_color(gpui_kit::transparent_black())
                .text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.text_color(rgb(theme::TEXT_SLATE_200)))
        })
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn render_general_tab(
    state: &ConnectionModalState,
    is_editing: bool,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let host_empty = state.host_input.read(cx).value().trim().is_empty();
    let port_val = state
        .port_input
        .read(cx)
        .value()
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_RDP_PORT);

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        // Name & Group
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(field_label("Nome da Conexão *"))
                        .child(input_container(
                            Input::new(&state.name_input)
                                .appearance(false)
                                .bordered(false)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(field_label("Grupo / Categoria"))
                        .child(if !state.is_new_group {
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(4.))
                                .children(state.existing_groups.iter().enumerate().map(
                                    |(i, grp)| {
                                        let active = state.group == *grp;
                                        let grp_click = grp.clone();
                                        div()
                                            .id(("grp-chip", i))
                                            .px(px(8.))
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
                                                if let Some(m) = &mut this.connection_modal {
                                                    m.group = grp_click.clone();
                                                    cx.notify();
                                                }
                                            }))
                                            .child(grp.clone())
                                    },
                                ))
                                .child(
                                    div()
                                        .id("grp-new-btn")
                                        .px(px(8.))
                                        .py(px(5.))
                                        .rounded(px(6.))
                                        .bg(rgb(theme::BG_SLATE_800))
                                        .text_size(px(11.))
                                        .text_color(rgb(theme::BLUE_400))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(m) = &mut this.connection_modal {
                                                m.is_new_group = true;
                                                cx.notify();
                                            }
                                        }))
                                        .child("+ Novo"),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(div().flex_1().child(input_container(
                                    Input::new(&state.custom_group_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .into_any_element(),
                                )))
                                .child(secondary_btn(
                                    "grp-cancel-new",
                                    "Cancelar",
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(m) = &mut this.connection_modal {
                                            m.is_new_group = false;
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .into_any_element()
                        }),
                ),
        )
        // Host & Port
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(field_label("Host / Endereço IP *"))
                        .child(input_container(
                            Input::new(&state.host_input)
                                .appearance(false)
                                .bordered(false)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .w(px(110.))
                        .flex()
                        .flex_col()
                        .child(field_label("Porta"))
                        .child(input_container(
                            Input::new(&state.port_input)
                                .appearance(false)
                                .bordered(false)
                                .into_any_element(),
                        )),
                ),
        )
        // Inline Ping Checker
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .p(px(12.))
                .rounded(px(8.))
                .bg(theme::color_alpha(theme::BG_SLATE_900, 0.65))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .text_xs()
                        .child(
                            Icon::new(IconName::Activity)
                                .size(px(15.))
                                .text_color(rgb(theme::BLUE_400)),
                        )
                        .child(
                            div()
                                .text_color(rgb(theme::TEXT_SLATE_300))
                                .child("Checar disponibilidade do Host:"),
                        )
                        .when_some(state.ping_result.as_ref(), |el, res| {
                            el.child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .text_size(px(11.))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .when(res.online, |s| {
                                        s.bg(rgb(theme::EMERALD_950))
                                            .border_1()
                                            .border_color(rgb(theme::EMERALD_800))
                                            .text_color(rgb(theme::EMERALD_400))
                                    })
                                    .when(!res.online, |s| {
                                        s.bg(rgb(theme::ROSE_950))
                                            .border_1()
                                            .border_color(rgb(theme::ROSE_800))
                                            .text_color(rgb(theme::ROSE_400))
                                    })
                                    .child(if res.online {
                                        format!(
                                            "Porta {port_val} Aberta ({}ms)",
                                            res.latency_ms.unwrap_or(0)
                                        )
                                    } else {
                                        res.error
                                            .clone()
                                            .unwrap_or_else(|| "Porta inacessível".to_string())
                                    }),
                            )
                        }),
                )
                .child(
                    div()
                        .id("conn-modal-test-ping")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(rgb(theme::BG_SLATE_800))
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(rgb(theme::TEXT_SLATE_200))
                        .when(state.ping_testing || host_empty, |s| s.opacity(0.5))
                        .when(!state.ping_testing && !host_empty, |s| {
                            s.cursor_pointer().hover(|h| h.bg(rgb(theme::BG_SLATE_700)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !host_empty {
                                this.test_modal_ping(cx);
                            }
                        }))
                        .child(if state.ping_testing {
                            "Testando..."
                        } else {
                            "Testar Porta"
                        }),
                ),
        )
        // Credentials Box
        .child(
            div()
                .p(px(16.))
                .rounded(px(12.))
                .bg(theme::color_alpha(theme::BG_SLATE_950, 0.5))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(IconName::Shield)
                                        .size(px(15.))
                                        .text_color(rgb(theme::BLUE_400)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::TEXT_WHITE))
                                        .child("Credenciais de Autenticação"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(rgb(theme::TEXT_SLATE_400))
                                .child("Protegido por DPAPI do Windows"),
                        ),
                )
                .child(
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .mb(px(4.))
                                        .child("Usuário"),
                                )
                                .child(input_container(
                                    Input::new(&state.username_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .into_any_element(),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .mb(px(4.))
                                        .child("Domínio (Opcional)"),
                                )
                                .child(input_container(
                                    Input::new(&state.domain_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .into_any_element(),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .mb(px(4.))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::TEXT_SLATE_400))
                                        .child("Senha"),
                                )
                                .when(
                                    is_editing
                                        && state.has_saved_password
                                        && state.password_input.read(cx).value().is_empty(),
                                    |el| {
                                        el.child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(rgb(theme::EMERALD_400))
                                                .child("(Senha já salva e segura)"),
                                        )
                                    },
                                ),
                        )
                        .child(input_container(
                            Input::new(&state.password_input)
                                .appearance(false)
                                .bordered(false)
                                .mask_toggle()
                                .into_any_element(),
                        )),
                ),
        )
        // Tags & Notes
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Tags (Separadas por vírgula)"))
                .child(input_container(
                    Input::new(&state.tags_input)
                        .appearance(false)
                        .bordered(false)
                        .into_any_element(),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(field_label("Notas / Observações"))
                .child(input_container(
                    Textarea::new(&state.notes_input)
                        .h(px(64.))
                        .appearance(false)
                        .bordered(false)
                        .into_any_element(),
                )),
        )
        .child(toggle_card(
            "conn-modal-inactive",
            state.is_inactive,
            false,
            "Marcar conexão como inativa",
            "Oculta o botão Conectar, desativa verificação de status (ping) e conexão automática.",
            cx.listener(|this, checked: &bool, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.is_inactive = *checked;
                    cx.notify();
                }
            }),
        ))
        .into_any_element()
}

fn render_display_tab(
    state: &ConnectionModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let resolutions = [
        ("1920x1080", "1920 x 1080 (Full HD)"),
        ("1600x900", "1600 x 900"),
        ("1366x768", "1366 x 768"),
        ("1280x720", "1280 x 720 (HD)"),
        ("2560x1440", "2560 x 1440 (2K QHD)"),
        ("3840x2160", "3840 x 2160 (4K UHD)"),
    ];
    let depths: &[(u8, &str)] = &[
        (32, "32 bits (Recomendado)"),
        (24, "24 bits"),
        (16, "16 bits (Mais rápido)"),
        (15, "15 bits"),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Modo de Tela"))
                .child(
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap(px(12.))
                        .child(screen_mode_card(
                            "disp-fs",
                            "Tela Cheia (Fullscreen)",
                            "Ocupa todo o monitor com barra de conexão no topo",
                            theme::BLUE_400,
                            state.screen_mode == ScreenMode::Fullscreen,
                            cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.connection_modal {
                                    m.screen_mode = ScreenMode::Fullscreen;
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(screen_mode_card(
                            "disp-custom",
                            "Resolução Específica",
                            "Abre em janela com resolução predefinida",
                            theme::CYAN_400,
                            state.screen_mode == ScreenMode::Custom,
                            cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.connection_modal {
                                    m.screen_mode = ScreenMode::Custom;
                                    cx.notify();
                                }
                            }),
                        )),
                ),
        )
        .when(state.screen_mode == ScreenMode::Custom, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(field_label("Resolução da Janela"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(resolutions.iter().enumerate().map(|(i, &(val, label))| {
                                let active = state.custom_resolution == val;
                                option_pill(
                                    ("res-opt", i),
                                    label,
                                    active,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.connection_modal {
                                            m.custom_resolution = val.to_string();
                                            cx.notify();
                                        }
                                    }),
                                )
                            })),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(field_label("Escalonamento (Modo Janela / Aba)"))
                .child(
                    div()
                        .grid()
                        .grid_cols(3)
                        .gap(px(10.))
                        .child(scaling_mode_card(
                            "disp-scale-real",
                            IconName::Square,
                            ScalingMode::RealScale,
                            theme::TEXT_SLATE_300,
                            state.scaling_mode == ScalingMode::RealScale,
                            cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.connection_modal {
                                    m.scaling_mode = ScalingMode::RealScale;
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(scaling_mode_card(
                            "disp-scale-fit",
                            IconName::Maximize,
                            ScalingMode::FitWindow,
                            theme::BLUE_400,
                            state.scaling_mode == ScalingMode::FitWindow,
                            cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.connection_modal {
                                    m.scaling_mode = ScalingMode::FitWindow;
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(scaling_mode_card(
                            "disp-scale-auto",
                            IconName::Monitor,
                            ScalingMode::AutoResize,
                            theme::CYAN_400,
                            state.scaling_mode == ScalingMode::AutoResize,
                            cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.connection_modal {
                                    m.scaling_mode = ScalingMode::AutoResize;
                                    cx.notify();
                                }
                            }),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(toggle_card(
                    "disp-multimon",
                    state.use_multimon,
                    false,
                    "Múltiplos Monitores",
                    "Estende a sessão de área de trabalho por todos os seus monitores físicos",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.connection_modal {
                            m.use_multimon = *checked;
                            cx.notify();
                        }
                    }),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(field_label("Profundidade de Cor"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(depths.iter().map(|&(bpp, label)| {
                            option_pill(
                                ("bpp-opt", bpp as usize),
                                label,
                                state.color_depth == bpp,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.connection_modal {
                                        m.color_depth = bpp;
                                        cx.notify();
                                    }
                                }),
                            )
                        })),
                ),
        )
        .into_any_element()
}

fn render_resources_tab(
    state: &ConnectionModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let audio_modes: &[(u8, &str)] = &[
        (0, "Reproduzir neste computador (Local)"),
        (1, "Deixar no computador remoto"),
        (2, "Não reproduzir som"),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(toggle_card(
            "res-clipboard",
            state.redirect_clipboard,
            false,
            "Área de Transferência (Clipboard)",
            "Permite copiar e colar textos e arquivos entre o computador local e o remoto",
            cx.listener(|this, checked, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.redirect_clipboard = *checked;
                    cx.notify();
                }
            }),
        ))
        .child(toggle_card(
            "res-drives",
            state.redirect_drives,
            false,
            "Unidades de Disco Locais",
            "Disponibiliza seus discos (C:, D:) dentro do Windows Explorer remoto",
            cx.listener(|this, checked, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.redirect_drives = *checked;
                    cx.notify();
                }
            }),
        ))
        .child(toggle_card(
            "res-printers",
            state.redirect_printers,
            false,
            "Impressoras",
            "Redireciona impressoras locais para imprimir do remoto",
            cx.listener(|this, checked, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.redirect_printers = *checked;
                    cx.notify();
                }
            }),
        ))
        .child(
            div()
                .p(px(16.))
                .rounded(px(12.))
                .bg(theme::color_alpha(theme::BG_SLATE_950, 0.45))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(field_label("Reprodução de Áudio Remoto"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(audio_modes.iter().map(|&(mode, label)| {
                            option_pill(
                                ("audio-opt", mode as usize),
                                label,
                                state.audio_mode == mode,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.connection_modal {
                                        m.audio_mode = mode;
                                        cx.notify();
                                    }
                                }),
                            )
                        })),
                )
                .child(toggle_card(
                    "res-audio-capture",
                    state.audio_capture,
                    false,
                    "Gravar a partir deste computador (Redirecionar Microfone)",
                    "Conecta com o microfone já ativado. Você pode ativar e desativar depois, na barra da conexão",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.connection_modal {
                            m.audio_capture = *checked;
                            cx.notify();
                        }
                    }),
                )),
        )
        .into_any_element()
}

fn render_experience_tab(
    state: &ConnectionModalState,
    cx: &mut Context<RdpManagerApp>,
) -> AnyElement {
    let conn_types: &[(u8, &str)] = &[
        (7, "Detectar automaticamente (Recomendado)"),
        (6, "LAN (10 Mbps+)"),
        (5, "Banda larga WAN"),
        (2, "Banda larga baixa velocidade"),
    ];

    let auto_connect_modes: &[(AutoConnectMode, &str, &str)] = &[
        (
            AutoConnectMode::ProfileDefault,
            "Padrão do perfil",
            "Segue o modo de exibição configurado na aba Tela deste perfil.",
        ),
        (
            AutoConnectMode::Tab,
            "Em aba no app",
            "Abre embutida em uma aba na janela principal.",
        ),
        (
            AutoConnectMode::Fullscreen,
            "Tela cheia",
            "Abre diretamente em tela cheia ao iniciar.",
        ),
        (
            AutoConnectMode::Detached,
            "Janela desacoplada",
            "Abre em uma janela separada e independente do app.",
        ),
    ];

    let auto_connect_desc = auto_connect_modes
        .iter()
        .find(|&&(m, _, _)| m == state.auto_connect_mode)
        .map(|&(_, _, d)| d)
        .unwrap_or("");

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(field_label("Otimização de Velocidade / Experiência"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(conn_types.iter().map(|&(ct, label)| {
                            option_pill(
                                ("conntype-opt", ct as usize),
                                label,
                                state.connection_type == ct,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.connection_modal {
                                        m.connection_type = ct;
                                        cx.notify();
                                    }
                                }),
                            )
                        })),
                ),
        )
        .child(toggle_card(
            "exp-admin-console",
            state.admin_console,
            false,
            "Conectar à Sessão de Console / Administrador (/admin)",
            "Útil para servidores Windows onde você precisa conectar na sessão zero (console físico)",
            cx.listener(|this, checked, _, cx| {
                if let Some(m) = &mut this.connection_modal {
                    m.admin_console = *checked;
                    cx.notify();
                }
            }),
        ))
        // RD Gateway
        .child(
            div()
                .p(px(16.))
                .rounded(px(12.))
                .bg(theme::color_alpha(theme::BG_SLATE_950, 0.45))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(toggle_card(
                    "exp-gateway",
                    state.enable_gateway,
                    false,
                    "Utilizar Gateway de Área de Trabalho Remota (RD Gateway)",
                    "Tunela a conexão RDP através de um servidor RD Gateway corporativo",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.connection_modal {
                            m.enable_gateway = *checked;
                            cx.notify();
                        }
                    }),
                ))
                .when(state.enable_gateway, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(field_label("Nome do Servidor Gateway"))
                                    .child(input_container(
                                        Input::new(&state.gateway_hostname_input)
                                            .appearance(false)
                                            .bordered(false)
                                            .into_any_element(),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(field_label("Usuário do Gateway (opcional)"))
                                    .child(input_container(
                                        Input::new(&state.gateway_username_input)
                                            .appearance(false)
                                            .bordered(false)
                                            .into_any_element(),
                                    )),
                            ),
                    )
                }),
        )
        // Auto-connect on startup
        .child(
            div()
                .p(px(16.))
                .rounded(px(12.))
                .bg(theme::color_alpha(theme::BG_SLATE_950, 0.45))
                .border_1()
                .border_color(rgb(theme::BORDER_SLATE_800))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(toggle_card(
                    "exp-auto-connect",
                    state.auto_connect,
                    false,
                    "Conectar automaticamente ao iniciar",
                    "Abre esta conexão automaticamente quando o Windows RDP Manager for iniciado",
                    cx.listener(|this, checked, _, cx| {
                        if let Some(m) = &mut this.connection_modal {
                            m.auto_connect = *checked;
                            cx.notify();
                        }
                    }),
                ))
                .when(state.auto_connect, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(field_label("Modo de Abertura Automática"))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(6.))
                                    .children(auto_connect_modes.iter().enumerate().map(
                                        |(i, &(mode, label, _))| {
                                            option_pill(
                                                ("autoconnect-opt", i),
                                                label,
                                                state.auto_connect_mode == mode,
                                                cx.listener(move |this, _, _, cx| {
                                                    if let Some(m) = &mut this.connection_modal {
                                                        m.auto_connect_mode = mode;
                                                        cx.notify();
                                                    }
                                                }),
                                            )
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(theme::TEXT_SLATE_400))
                                    .child(auto_connect_desc),
                            ),
                    )
                }),
        )
        .into_any_element()
}

fn scaling_mode_card(
    id: &'static str,
    icon: IconName,
    mode: ScalingMode,
    icon_color: u32,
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
                .text_color(rgb(theme::TEXT_WHITE))
        })
        .when(!active, |s| {
            s.bg(rgb(theme::BG_SLATE_900))
                .border_color(rgb(theme::BORDER_SLATE_800))
                .text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.border_color(rgb(theme::BORDER_SLATE_700)))
        })
        .on_click(on_click)
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(Icon::new(icon).size(px(15.)).text_color(rgb(icon_color)))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .child(mode.label()),
                ),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT_SLATE_400))
                .child(mode.description()),
        )
        .into_any_element()
}

fn screen_mode_card(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    icon_color: u32,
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
                .text_color(rgb(theme::TEXT_WHITE))
        })
        .when(!active, |s| {
            s.bg(rgb(theme::BG_SLATE_900))
                .border_color(rgb(theme::BORDER_SLATE_800))
                .text_color(rgb(theme::TEXT_SLATE_400))
                .hover(|h| h.border_color(rgb(theme::BORDER_SLATE_700)))
        })
        .on_click(on_click)
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.))
        .child(
            Icon::new(IconName::Monitor)
                .size(px(18.))
                .text_color(rgb(icon_color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .child(title),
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

fn option_pill(
    id: (&'static str, usize),
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .text_xs()
        .cursor_pointer()
        .when(active, |s| {
            s.bg(rgb(theme::BLUE_600))
                .border_color(rgb(theme::BLUE_500))
                .text_color(rgb(theme::TEXT_WHITE))
        })
        .when(!active, |s| {
            s.bg(rgb(theme::BG_SLATE_900))
                .border_color(rgb(theme::BORDER_SLATE_700))
                .text_color(rgb(theme::TEXT_SLATE_300))
                .hover(|h| h.border_color(rgb(theme::TEXT_SLATE_500)))
        })
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

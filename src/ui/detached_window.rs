use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    WindowControlArea, div, px, rgb,
};

use crate::models::ScalingMode;
use crate::platform::{AppEvent, window_control};
use crate::services::ironrdp_session::SessionStatus;
use crate::ui::rdp_session::{
    CaptureActionKind, RdpSession, SessionMenuKind, ToolbarButtonTone, capture_menu_button,
    scaling_menu_button, toolbar_icon_button,
};
use crate::ui::theme;

/// Native window title for a detached session (shown in Alt+Tab / taskbar).
pub fn session_window_title(conn: &crate::models::RdpConnection) -> String {
    format!("{} ({}:{})", conn.name, conn.host, conn.port)
}

/// Standalone GPUI window hosting a single undocked `RdpSession`.
/// Closing via "Voltar para o app" re-docks the live session without disconnecting;
/// closing via the window X button terminates the session.
pub struct DetachedSessionWindow {
    pub session_id: String,
    pub session: Entity<RdpSession>,
    pub is_fullscreen: bool,
    pub reattaching: bool,
    pub app_tx: async_channel::Sender<AppEvent>,
    native_title: String,
    _size_tracking: Subscription,
}

impl DetachedSessionWindow {
    pub fn new(
        session_id: String,
        session: Entity<RdpSession>,
        start_fullscreen: bool,
        app_tx: async_channel::Sender<AppEvent>,
        size_tracking: Subscription,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();

        let weak_self = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = weak_self.update(cx, |win, _| {
                if !win.reattaching {
                    let _ = win.app_tx.try_send(AppEvent::CloseSession(win.session_id.clone()));
                }
            });
            true
        });

        session.update(cx, |s, cx| {
            s.is_fullscreen = start_fullscreen;
            s.is_detached = true;
            cx.notify();
        });

        let focus = session.read(cx).focus_handle.clone();
        window.focus(&focus, cx);

        let native_title = session_window_title(&session.read(cx).conn);
        window.set_window_title(&native_title);

        Self {
            session_id,
            session,
            is_fullscreen: start_fullscreen,
            reattaching: false,
            app_tx,
            native_title,
            _size_tracking: size_tracking,
        }
    }

    pub fn enter_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_fullscreen {
            self.is_fullscreen = true;
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
        self.session.update(cx, |s, cx| {
            s.is_fullscreen = true;
            s.is_detached = true;
            cx.notify();
        });
        cx.notify();
    }

    pub fn exit_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen {
            self.is_fullscreen = false;
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
        self.session.update(cx, |s, cx| {
            s.is_fullscreen = false;
            cx.notify();
        });
        cx.notify();
    }

    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_fs = self.session.read(cx).is_fullscreen;
        if is_fs {
            self.exit_fullscreen(window, cx);
        } else {
            self.enter_fullscreen(window, cx);
        }
    }

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let audio_controls = self
            .session
            .update(cx, |s, cx| s.render_audio_controls("det", cx));
        let session = self.session.read(cx);
        let name = session.conn.name.clone();
        let host_label = format!("{}:{}", session.conn.host, session.conn.port);
        let dot_color = match &session.status {
            SessionStatus::Connecting => theme::AMBER_400,
            SessionStatus::Connected => theme::EMERALD_400,
            SessionStatus::Disconnected(_) => theme::ROSE_400,
        };
        let is_disconnected = matches!(session.status, SessionStatus::Disconnected(_));
        let scaling_mode = session.scaling_mode;
        let is_recording = session.is_recording();
        let open_menu = session.open_menu;
        let is_max = window_control::hwnd_from_window(window)
            .map(window_control::is_window_maximized)
            .unwrap_or(false);
        let id = self.session_id.clone();

        div()
            .h(px(34.))
            .w_full()
            .flex_shrink_0()
            .bg(rgb(theme::BG_TITLEBAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SLATE_800))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .px(px(12.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(dot_color)).flex_shrink_0())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::TEXT_SLATE_100))
                            .truncate()
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_SLATE_400))
                            .truncate()
                            .child(host_label),
                    ),
            )
            .child(
                div()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .pr(px(4.))
                    .flex_shrink_0()
                    .child(audio_controls)
                    .child(capture_menu_button(
                        SharedString::from(format!("det-screenshot-{id}")),
                        IconName::Camera,
                        "Capturar tela (PNG + área de transferência)",
                        if open_menu == Some(SessionMenuKind::Screenshot) {
                            ToolbarButtonTone::Active
                        } else {
                            ToolbarButtonTone::Normal
                        },
                        open_menu == Some(SessionMenuKind::Screenshot),
                        "Tela inteira",
                        "Selecionar área...",
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |s, cx| s.toggle_menu(SessionMenuKind::Screenshot, cx));
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |s, cx| s.take_screenshot_with_region(None, cx));
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session.update(cx, |s, cx| {
                                s.begin_region_selection(CaptureActionKind::Screenshot, cx)
                            });
                        }),
                    ))
                    .child(capture_menu_button(
                        SharedString::from(format!("det-record-{id}")),
                        if is_recording {
                            IconName::CircleStop
                        } else {
                            IconName::Video
                        },
                        if is_recording {
                            "Parar gravação"
                        } else {
                            "Gravar vídeo"
                        },
                        if is_recording {
                            ToolbarButtonTone::Recording
                        } else if open_menu == Some(SessionMenuKind::Record) {
                            ToolbarButtonTone::Active
                        } else {
                            ToolbarButtonTone::Normal
                        },
                        !is_recording && open_menu == Some(SessionMenuKind::Record),
                        "Gravar tela inteira",
                        "Gravar área selecionada...",
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |s, cx| s.toggle_menu(SessionMenuKind::Record, cx));
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |s, cx| s.start_recording_with_region(None, cx));
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session.update(cx, |s, cx| {
                                s.begin_region_selection(CaptureActionKind::Record, cx)
                            });
                        }),
                    ))
                    .child(scaling_menu_button(
                        SharedString::from(format!("det-scaling-{id}")),
                        scaling_mode,
                        open_menu == Some(SessionMenuKind::Scaling),
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |s, cx| s.toggle_menu(SessionMenuKind::Scaling, cx));
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session.update(cx, |s, cx| {
                                s.set_scaling_mode(ScalingMode::RealScale, cx)
                            });
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session.update(cx, |s, cx| {
                                s.set_scaling_mode(ScalingMode::FitWindow, cx)
                            });
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.session.update(cx, |s, cx| {
                                s.set_scaling_mode(ScalingMode::AutoResize, cx)
                            });
                        }),
                    ))
                    .when(is_disconnected, |el| {
                        el.child(toolbar_icon_button(
                            SharedString::from(format!("det-reconnect-{id}")),
                            IconName::RefreshCw,
                            "Reconectar",
                            ToolbarButtonTone::Normal,
                            cx.listener(|this, _, _, cx| {
                                this.session.update(cx, |s, cx| s.reconnect(cx));
                            }),
                        ))
                    })
                    .child(toolbar_icon_button(
                        SharedString::from(format!("det-redock-{id}")),
                        IconName::ArrowDownLeft,
                        "Voltar para aba",
                        ToolbarButtonTone::Normal,
                        cx.listener(|this, _, window, cx| {
                            this.reattaching = true;
                            let _ = this
                                .app_tx
                                .try_send(AppEvent::RedockSession(this.session_id.clone()));
                            window.remove_window();
                            cx.stop_propagation();
                        }),
                    ))
                    .child(toolbar_icon_button(
                        SharedString::from(format!("det-fullscreen-{id}")),
                        IconName::Maximize2,
                        "Tela cheia",
                        ToolbarButtonTone::Normal,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_fullscreen(window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .w(px(1.))
                            .h(px(16.))
                            .mx(px(4.))
                            .bg(rgb(theme::BORDER_SLATE_800)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("det-min-{id}")))
                            .w(px(32.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme::TEXT_SLATE_400))
                            .hover(|s| {
                                s.bg(rgb(theme::BG_SLATE_800))
                                    .text_color(rgb(theme::TEXT_WHITE))
                            })
                            .cursor_pointer()
                            .tooltip(|window, cx| Tooltip::new("Minimizar").build(window, cx))
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.minimize_window();
                                cx.stop_propagation();
                            })
                            .child(Icon::new(IconName::Minus).size(px(13.))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("det-max-{id}")))
                            .w(px(32.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme::TEXT_SLATE_400))
                            .hover(|s| {
                                s.bg(rgb(theme::BG_SLATE_800))
                                    .text_color(rgb(theme::TEXT_WHITE))
                            })
                            .cursor_pointer()
                            .tooltip(move |window, cx| {
                                Tooltip::new(if is_max { "Restaurar" } else { "Maximizar" })
                                    .build(window, cx)
                            })
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                if let Some(hwnd) = window_control::hwnd_from_window(window) {
                                    window_control::toggle_maximize(hwnd);
                                } else {
                                    window.zoom_window();
                                }
                                cx.stop_propagation();
                            })
                            .child(
                                Icon::new(if is_max {
                                    IconName::Copy
                                } else {
                                    IconName::Square
                                })
                                .size(px(12.)),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("det-close-{id}")))
                            .w(px(36.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme::TEXT_SLATE_400))
                            .hover(|s| s.bg(rgb(theme::RED_600)).text_color(rgb(theme::TEXT_WHITE)))
                            .cursor_pointer()
                            .tooltip(|window, cx| Tooltip::new("Fechar").build(window, cx))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                if !this.reattaching {
                                    let _ = this
                                        .app_tx
                                        .try_send(AppEvent::CloseSession(this.session_id.clone()));
                                }
                                window.remove_window();
                                cx.stop_propagation();
                            }))
                            .child(Icon::new(IconName::X).size(px(13.))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for DetachedSessionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Mantém o título nativo em sincronia caso a conexão seja editada.
        let title = session_window_title(&self.session.read(cx).conn);
        if title != self.native_title {
            window.set_window_title(&title);
            self.native_title = title;
        }

        let is_fullscreen = self.session.read(cx).is_fullscreen;
        let session_view = self
            .session
            .update(cx, |s, cx| s.render_session_view(window, cx));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG_SHELL))
            .when(!is_fullscreen, |el| el.child(self.render_titlebar(window, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(session_view),
            )
    }
}

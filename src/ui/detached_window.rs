use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    WindowControlArea, div, img, px,
};

use crate::platform::{AppEvent, window_control};
use crate::ui::rdp_session::{RdpSession, ToolTone, status_badge_info, tool_button};
use crate::ui::theme;
use crate::ui::title_bar::{TITLE_BAR_HEIGHT, caption_buttons, small_app_icon_image};
use crate::ui::widgets::glyph;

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
                    let _ = win
                        .app_tx
                        .try_send(AppEvent::CloseSession(win.session_id.clone()));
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
        window_control::set_dark_frame(window, theme::palette(cx).dark);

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
        let p = theme::palette(cx);
        let tools = self.session.update(cx, |s, cx| s.render_tools("det", cx));
        let session = self.session.read(cx);
        let name = session.conn.name.clone();
        let (dot_color, status_label) = status_badge_info(&session.status, session.frame_size, &p);
        let details = SharedString::from(format!(
            "{}:{} • {status_label}",
            session.conn.host, session.conn.port
        ));
        let id = self.session_id.clone();

        div()
            .h(px(TITLE_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .id("det-drag-region")
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .px(px(16.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .tooltip(move |window, cx| Tooltip::new(details.clone()).build(window, cx))
                    .child(img(small_app_icon_image()).size(px(18.)).flex_shrink_0())
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(dot_color)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(2.))
                    .mr(px(8.))
                    .child(tools)
                    .child(tool_button(
                        SharedString::from(format!("det-redock-{id}")),
                        glyph::DOCK,
                        "Voltar para aba",
                        ToolTone::Normal,
                        &p,
                        cx.listener(|this, _, window, cx| {
                            this.reattaching = true;
                            let _ = this
                                .app_tx
                                .try_send(AppEvent::RedockSession(this.session_id.clone()));
                            window.remove_window();
                            cx.stop_propagation();
                        }),
                    ))
                    .child(tool_button(
                        SharedString::from(format!("det-fullscreen-{id}")),
                        glyph::FULLSCREEN,
                        "Tela cheia",
                        ToolTone::Normal,
                        &p,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_fullscreen(window, cx);
                        }),
                    )),
            )
            .child(caption_buttons(
                window,
                &p,
                |_, window, _| window.minimize_window(),
                cx.listener(|this, _, window, _| {
                    if !this.reattaching {
                        let _ = this
                            .app_tx
                            .try_send(AppEvent::CloseSession(this.session_id.clone()));
                    }
                    window.remove_window();
                }),
            ))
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

        let p = theme::palette(cx);
        let is_fullscreen = self.session.read(cx).is_fullscreen;
        let session_view = self
            .session
            .update(cx, |s, cx| s.render_session_view(window, cx));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .font_family(gpui_kit::component::Theme::global(cx).font_family.clone())
            .text_color(p.text)
            .when(!is_fullscreen, |el| {
                el.child(self.render_titlebar(window, cx))
            })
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

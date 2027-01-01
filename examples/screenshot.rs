//! Abre uma tela do aplicativo com conexões fictícias, para capturas e conferência visual.
//! Argumentos: tela (veja `open_screen`) e tema (`dark` ou `light`).
//!
//! Não use diretamente: execute `scripts/generate-screenshots.ps1`.
//! Os dados ficam em uma pasta temporária e nenhuma conexão de rede é feita.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AppContext, Bounds, Context, QuitMode, RenderImage, TitlebarOptions, Window, WindowBounds,
    WindowOptions, px, size,
};
use image::{Frame, Rgba, RgbaImage};
use ironrdp_rdpsnd_native::AudioDeviceInfo;
use serde_json::{Value, json};

use windows_rdp_manager::models::{PingResult, TrustedCertificate};
use windows_rdp_manager::platform::app_identity::APP_USER_MODEL_ID;
use windows_rdp_manager::platform::single_instance::CliArgs;
use windows_rdp_manager::platform::{AppEvent, window_control};
use windows_rdp_manager::services::audio::AudioDevices;
use windows_rdp_manager::services::certificate_trust::{UntrustedCertificate, fingerprint};
use windows_rdp_manager::services::ironrdp_session::SessionStatus;
use windows_rdp_manager::services::storage::StorageService;
use windows_rdp_manager::services::updater::{ReleaseInfo, UpdateStatus};
use windows_rdp_manager::ui::app::{ActiveTab, RdpManagerApp, ViewMode};
use windows_rdp_manager::ui::modals::connection_modal::ConnectionTab;
use windows_rdp_manager::ui::modals::password_modal::PasswordModalState;
use windows_rdp_manager::ui::rdp_session::{RdpSession, SessionMenuKind};
use windows_rdp_manager::ui::theme::{Palette, apply_fixed_theme};

/// Encerra sozinho caso o script seja interrompido.
const MAX_LIFETIME: Duration = Duration::from_secs(60);

struct Demo {
    name: &'static str,
    group: &'static str,
    host: &'static str,
    domain: Option<&'static str>,
    username: &'static str,
    tags: &'static [&'static str],
    favorite: bool,
    last_connected_at: Option<u64>,
    /// `None` = offline.
    latency_ms: Option<u64>,
    extra: fn() -> Value,
}

fn no_extra() -> Value {
    json!({})
}
fn admin() -> Value {
    json!({ "experience": { "adminConsole": true } })
}
fn drives() -> Value {
    json!({ "resources": { "redirectDrives": true } })
}
fn multimon() -> Value {
    json!({ "display": { "useMultimon": true }, "resources": { "redirectDrives": true } })
}

// Nomes, usuários e endereços inventados.
#[rustfmt::skip]
const DEMO: &[Demo] = &[
    Demo { name: "INFRA-DC01-AD", group: "Infraestrutura", host: "192.168.10.10", domain: Some("CORP"), username: "admin_infra", tags: &["ad"], favorite: true, last_connected_at: Some(1_790_000_000_000), latency_ms: Some(4), extra: admin },
    Demo { name: "PRD-APP-SERVER-01", group: "Produção", host: "10.0.1.15", domain: Some("CORP"), username: "administrator", tags: &["web"], favorite: true, last_connected_at: Some(1_790_007_200_000), latency_ms: Some(9), extra: multimon },
    Demo { name: "PRD-SQL-NODE1", group: "Produção", host: "10.0.1.40", domain: Some("CORP"), username: "dba_admin", tags: &["ad"], favorite: true, last_connected_at: Some(1_789_930_000_000), latency_ms: Some(6), extra: admin },
    Demo { name: "DEV-BUILD-WIN11", group: "Desenvolvimento", host: "192.168.30.50", domain: None, username: "developer", tags: &["web"], favorite: false, last_connected_at: Some(1_789_990_000_000), latency_ms: Some(15), extra: multimon },
    Demo { name: "HML-ERP-01", group: "Homologação", host: "172.16.2.100", domain: None, username: "erp_operador", tags: &["web"], favorite: false, last_connected_at: Some(1_789_920_000_000), latency_ms: Some(24), extra: drives },
    Demo { name: "HML-QA-WORKBENCH", group: "Homologação", host: "172.16.2.110", domain: None, username: "tester01", tags: &[], favorite: false, last_connected_at: None, latency_ms: None, extra: no_extra },
];

fn connections_json() -> Value {
    DEMO.iter()
        .enumerate()
        .map(|(i, d)| {
            let mut conn = json!({
                "id": format!("demo-{i}"),
                "name": d.name,
                "group": d.group,
                "host": d.host,
                "domain": d.domain,
                "username": d.username,
                "tags": d.tags,
                "isFavorite": d.favorite,
                "lastConnectedAt": d.last_connected_at,
            });
            if let (Some(conn), Value::Object(extra)) = (conn.as_object_mut(), (d.extra)()) {
                conn.extend(extra);
            }
            conn
        })
        .collect()
}

fn open_screen(
    app: &mut RdpManagerApp,
    screen: &str,
    window: &mut Window,
    cx: &mut Context<RdpManagerApp>,
) {
    let conn = app
        .connections
        .iter()
        .find(|c| c.host == "10.0.1.15")
        .unwrap()
        .clone();
    let mut edit = |app: &mut RdpManagerApp, tab, cx: &mut Context<RdpManagerApp>| {
        app.open_edit_connection_modal(conn.clone(), window, cx);
        app.connection_modal.as_mut().unwrap().active_tab = tab;
    };
    match screen {
        "inactive" | "inactive-list" => {
            for conn in &mut app.connections {
                conn.is_inactive = matches!(conn.host.as_str(), "192.168.30.50" | "172.16.2.100");
            }
            if screen == "inactive-list" {
                app.view_mode = ViewMode::List;
            }
        }
        "list" => app.view_mode = ViewMode::List,
        "grid" => app.view_mode = ViewMode::Grid,
        "menu" => app.open_card_menu_id = Some(conn.id.clone()),
        "edit" => edit(app, ConnectionTab::General, cx),
        "edit-display" => edit(app, ConnectionTab::Display, cx),
        "edit-resources" => edit(app, ConnectionTab::Resources, cx),
        "edit-advanced" => edit(app, ConnectionTab::Experience, cx),
        "settings" => {
            app.open_settings_modal(window, cx);
            // Troca os dispositivos deste computador por nomes fictícios.
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let device = |name: &str| AudioDeviceInfo {
                    id: name.into(),
                    name: name.into(),
                    is_default: true,
                };
                let _ = this.update(cx, |app, cx| {
                    app.settings_modal.as_mut().unwrap().audio_devices = Some(AudioDevices {
                        outputs: vec![device("Alto-falantes")],
                        inputs: vec![device("Microfone interno")],
                    });
                    cx.notify();
                });
            })
            .detach();
        }
        "backup" => app.open_export_import_modal(window, cx),
        "about" => app.open_about_modal(cx),
        "password" => {
            app.password_modal = Some(PasswordModalState::new(conn, "exemplo".to_string().into()));
        }
        "delete" => app.connection_to_delete = Some(conn.id.clone()),
        "update" => {
            app.update_status = UpdateStatus::Available(ReleaseInfo {
                version: "9.9.9".into(),
                tag_name: "v9.9.9".into(),
                name: "v9.9.9".into(),
                notes: "- Interface nova\n- Correções de som".into(),
                html_url: String::new(),
                asset_name: String::new(),
                download_url: String::new(),
                asset_size: 21_000_000,
                is_installer: true,
            });
            app.is_update_modal_open = true;
        }
        "session" | "session-ended" | "session-fullscreen" | "certificate"
        | "certificate-changed" => {
            let ended = screen == "session-ended";
            let certificate = screen.starts_with("certificate");
            for (idx, conn) in app.connections.clone().into_iter().take(3).enumerate() {
                let (id, tx, storage) = (conn.id.clone(), app.app_tx.clone(), app.storage.clone());
                let session = cx.new(|cx| {
                    let mut session = RdpSession::new(conn, tx, storage, cx);
                    session.current_frame = (!certificate).then(demo_desktop);
                    session.frame_size = (1600, 900);
                    session.status = if certificate && idx == 0 {
                        SessionStatus::UntrustedCertificate(demo_certificate(
                            screen == "certificate-changed",
                        ))
                    } else if ended && idx == 0 {
                        SessionStatus::Disconnected("o servidor fechou a conexão.".into())
                    } else {
                        SessionStatus::Connected
                    };
                    session.is_fullscreen = screen == "session-fullscreen";
                    session.open_menu = (!ended && !certificate).then_some(SessionMenuKind::Volume);
                    session
                });
                app.sessions.insert(id.clone(), session);
                app.docked_tabs.push(id);
            }
            app.active_tab = ActiveTab::Session(app.docked_tabs[0].clone());
        }
        other => panic!("tela desconhecida: {other}"),
    }
}

fn demo_certificate(changed: bool) -> Box<UntrustedCertificate> {
    Box::new(UntrustedCertificate {
        endpoint: if changed { "gateway.exemplo.com:443" } else { "10.0.1.15:3389" }.into(),
        is_gateway: changed,
        fingerprint: fingerprint(b"novo"),
        reason: "O certificado não foi emitido por uma autoridade confiável.",
        subject: Some(if changed { "gateway.exemplo.com" } else { "PRD-APP-SERVER-01" }.into()),
        valid_until: Some("14/05/2028".into()),
        previous: changed.then(|| TrustedCertificate {
            fingerprint: fingerprint(b"anterior"),
            trusted_at: 1_790_000_000_000,
        }),
    })
}

/// Área de trabalho remota fictícia, em BGRA como as imagens da sessão.
fn demo_desktop() -> Arc<RenderImage> {
    let image = RgbaImage::from_fn(1600, 900, |x, y| {
        let light = (x + y) as f32 / 2500.;
        Rgba([
            110 + (90. * light) as u8,
            50 + (70. * light) as u8,
            20 + (30. * light) as u8,
            255,
        ])
    });
    Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(image)]))
}

fn main() {
    // O app grava a Jump List com este ID: em release seria a do aplicativo instalado.
    assert!(
        APP_USER_MODEL_ID.ends_with(".dev"),
        "Execute sem --release para não afetar o aplicativo instalado"
    );
    window_control::set_app_user_model_id();
    let mut args = std::env::args().skip(1);
    let screen = args.next().unwrap_or_else(|| "grid".into());
    let dark = args.next().is_none_or(|theme| theme != "light");

    // O script localiza a janela por este título.
    let window_title = format!(
        "rdp-manager-screenshot-{screen}-{}",
        if dark { "dark" } else { "light" }
    );

    let dir = tempfile::tempdir().expect("pasta temporária");
    let settings = json!({ "autoCheckPing": false, "autoCheckUpdates": false });
    std::fs::write(
        dir.path().join("connections.json"),
        connections_json().to_string(),
    )
    .unwrap();
    std::fs::write(dir.path().join("settings.json"), settings.to_string()).unwrap();
    let storage = Arc::new(StorageService::with_dir(dir.path().to_path_buf()));

    let (event_tx, event_rx) = async_channel::unbounded::<AppEvent>();

    gpui_kit::application()
        .with_assets(windows_rdp_manager::ui::assets::AppAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            windows_rdp_manager::ui::actions::bind_keys(cx);
            // Mica não aparece nas capturas; a cor de destaque é a padrão do Windows.
            let accent = if dark { 0x4cc2ff } else { 0x005fb8 };
            apply_fixed_theme(Palette::new(dark, accent, false), cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(640.)),
                    cx,
                ))),
                focus: false,
                titlebar: Some(TitlebarOptions {
                    title: Some(window_title.into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    let cli = CliArgs::default();
                    let mut app =
                        RdpManagerApp::new(storage, event_tx, None, event_rx, cli, window, cx);
                    for conn in app.connections.clone() {
                        let demo = DEMO.iter().find(|d| d.host == conn.host).unwrap();
                        app.add_ping_result(PingResult {
                            port: conn.effective_port(),
                            host: conn.host,
                            online: demo.latency_ms.is_some(),
                            latency_ms: demo.latency_ms,
                            error: None,
                        });
                    }
                    open_screen(&mut app, &screen, window, cx);
                    app
                })
            })
            .expect("Falha ao abrir a janela");

            cx.spawn(async move |cx| {
                cx.background_executor().timer(MAX_LIFETIME).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

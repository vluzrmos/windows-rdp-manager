//! Abre a janela principal com conexões fictícias para capturar a tela de referência do README.
//!
//! Não use diretamente: execute `scripts/generate-screenshots.ps1`.
//! Os dados ficam em uma pasta temporária e nenhuma conexão de rede é feita.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AppContext, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use serde_json::{Value, json};

use windows_rdp_manager::models::PingResult;
use windows_rdp_manager::platform::app_identity::APP_USER_MODEL_ID;
use windows_rdp_manager::platform::single_instance::CliArgs;
use windows_rdp_manager::platform::{AppEvent, window_control};
use windows_rdp_manager::services::storage::StorageService;
use windows_rdp_manager::ui::app::RdpManagerApp;
use windows_rdp_manager::ui::theme::apply_dark_theme;

/// Título usado pelo script para localizar a janela.
const WINDOW_TITLE: &str = "rdp-manager-screenshot";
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

fn main() {
    // O app grava a Jump List com este ID: em release seria a do aplicativo instalado.
    assert!(
        APP_USER_MODEL_ID.ends_with(".dev"),
        "Execute sem --release para não afetar o aplicativo instalado"
    );
    window_control::set_app_user_model_id();

    let dir = tempfile::tempdir().expect("pasta temporária");
    let settings = json!({ "autoCheckPing": false, "autoCheckUpdates": false });
    std::fs::write(dir.path().join("connections.json"), connections_json().to_string()).unwrap();
    std::fs::write(dir.path().join("settings.json"), settings.to_string()).unwrap();
    let storage = Arc::new(StorageService::with_dir(dir.path().to_path_buf()));

    let (event_tx, event_rx) = async_channel::unbounded::<AppEvent>();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_dark_theme(cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(640.)),
                    cx,
                ))),
                focus: false,
                titlebar: Some(TitlebarOptions {
                    title: Some(WINDOW_TITLE.into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    let cli = CliArgs::default();
                    let mut app =
                        RdpManagerApp::new(storage, event_tx, None, event_rx, cli, window, cx);
                    for conn in &app.connections {
                        let demo = DEMO.iter().find(|d| d.host == conn.host).unwrap();
                        let port = conn.effective_port();
                        app.ping_results.insert(
                            format!("{}:{port}", conn.host),
                            PingResult {
                                host: conn.host.clone(),
                                port,
                                online: demo.latency_ms.is_some(),
                                latency_ms: demo.latency_ms,
                                error: None,
                            },
                        );
                    }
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

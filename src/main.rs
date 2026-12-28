#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::{AppContext, QuitMode, TitlebarOptions, WindowOptions};

use windows_rdp_manager::build_info::APP_VERSION;
use windows_rdp_manager::models::WindowKey;
use windows_rdp_manager::platform::app_identity::APP_NAME;
use windows_rdp_manager::platform::single_instance::{CliArgs, try_acquire_or_forward};
use windows_rdp_manager::platform::tray::TrayController;
use windows_rdp_manager::platform::{AppEvent, window_control};
use windows_rdp_manager::services::ensure_tls_crypto_provider;
use windows_rdp_manager::services::storage::StorageService;
use windows_rdp_manager::ui::actions::bind_keys;
use windows_rdp_manager::ui::app::RdpManagerApp;
use windows_rdp_manager::ui::assets::AppAssets;
use windows_rdp_manager::ui::theme;
use windows_rdp_manager::ui::window_size::{
    MAIN_MIN_SIZE, opening_bounds, opening_size, to_gpui_size,
};

fn main() {
    window_control::set_app_user_model_id();
    ensure_tls_crypto_provider();

    let cli = CliArgs::from_env();
    let (event_tx, event_rx) = async_channel::unbounded::<AppEvent>();

    let Some(_instance_guard) = try_acquire_or_forward(&cli, event_tx.clone()) else {
        return;
    };

    let storage = Arc::new(StorageService::default_user_data());
    let initial_connections = storage.get_connections();
    if storage.take_first_run_of(APP_VERSION) {
        window_control::refresh_shell_icons();
    }

    gpui_kit::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply_preference(storage.get_settings().theme, cx);
            bind_keys(cx);

            let tray = TrayController::new(event_tx.clone(), &initial_connections).ok();

            // Um redimensionamento logo antes de sair ainda pode não ter ido para o disco.
            let storage_quit = Arc::clone(&storage);
            cx.on_app_quit(move |_| {
                let _ = storage_quit.flush_window_sizes();
                async {}
            })
            .detach();

            let opened = opening_size(&storage, &WindowKey::Main, cx);
            let options = WindowOptions {
                window_bounds: Some(opening_bounds(opened, cx)),
                window_min_size: Some(to_gpui_size(MAIN_MIN_SIZE)),
                show: !cli.hidden,
                focus: !cli.hidden,
                window_background: theme::window_background(cx),
                // Título nativo da janela (Alt+Tab, barra de tarefas). A barra
                // de título é desenhada pelo app, mas o HWND precisa do texto.
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };

            let storage_win = Arc::clone(&storage);
            let app_tx_win = event_tx.clone();
            let cli_win = cli.clone();

            let (_window_handle, app_entity) = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    RdpManagerApp::new(
                        storage_win,
                        app_tx_win,
                        tray,
                        event_rx,
                        cli_win,
                        window,
                        cx,
                    )
                })
            })
            .expect("Falha ao abrir janela principal");

            let app_for_close = app_entity.clone();
            let _ = _window_handle.update(cx, |_, window, cx| {
                window.on_window_should_close(cx, move |window, cx| {
                    let should_close = app_for_close.update(cx, |app, cx| {
                        if app.settings.minimize_to_tray
                            && app.settings.close_to_tray
                            && !app.is_quitting
                        {
                            if let Some(hwnd) = window_control::hwnd_from_window(window) {
                                window_control::hide_window(hwnd);
                            }
                            false
                        } else {
                            app.is_quitting = true;
                            app.tray.take();
                            app.disconnect_all_sessions(cx);
                            true
                        }
                    });
                    if should_close {
                        cx.quit();
                    }
                    should_close
                });
            });
        });
}

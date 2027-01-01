//! Unidades e impressoras compartilhadas: o que a sessão anuncia ao servidor em cada configuração.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use ironrdp_client::rdp::{RdpdrBackendFactory as _, RdpdrBackendProduct};
use ironrdp_rdpdr_native::WindowsPrinterSelection;
use windows_rdp_manager::models::RdpLocalResources;
use windows_rdp_manager::platform::single_instance::CliArgs;
use windows_rdp_manager::services::device_redirection::{
    backend_factory, local_drives, selected_drives, toggle_drive,
};
use windows_rdp_manager::services::storage::StorageService;
use windows_rdp_manager::ui::app::RdpManagerApp;
use windows_rdp_manager::ui::modals::connection_modal::ConnectionTab;

fn resources(drives: bool, letters: Option<&[&str]>, printers: bool) -> RdpLocalResources {
    RdpLocalResources {
        redirect_drives: drives,
        drives_to_redirect: letters.map(|l| l.iter().map(|d| d.to_string()).collect()),
        redirect_printers: printers,
        ..RdpLocalResources::default()
    }
}

fn product(resources: &RdpLocalResources) -> RdpdrBackendProduct {
    let factory = backend_factory(resources)
        .unwrap()
        .expect("compartilhamento ativado");
    factory.build_rdpdr_backend().unwrap()
}

fn announced_drives(resources: &RdpLocalResources) -> Vec<String> {
    product(resources)
        .initial_drives()
        .iter()
        .map(|d| d.name().to_string())
        .collect()
}

fn system_drive() -> String {
    std::env::var("SystemDrive").unwrap().to_uppercase()
}

#[test]
fn nothing_is_shared_when_both_options_are_off() {
    assert!(
        backend_factory(&RdpLocalResources::default())
            .unwrap()
            .is_none()
    );
    // Uma escolha de unidades guardada não vale com a opção desativada.
    assert!(
        backend_factory(&resources(false, Some(&["C:"]), false))
            .unwrap()
            .is_none()
    );
}

#[test]
fn only_the_chosen_drives_are_announced() {
    let system = system_drive();
    assert_eq!(
        announced_drives(&resources(true, Some(&[&system]), false)),
        vec![system.clone()]
    );

    let missing = ('A'..='Z')
        .find(|l| !local_drives().contains(l))
        .unwrap()
        .to_string();
    assert_eq!(
        announced_drives(&resources(true, Some(&[&system, &missing]), false)),
        [system]
    );
    assert!(announced_drives(&resources(true, Some(&["pasta"]), false)).is_empty());
}

#[test]
fn all_drives_are_announced_without_a_choice() {
    let all: Vec<String> = local_drives().iter().map(|l| format!("{l}:")).collect();
    assert!(all.contains(&system_drive()));
    for letters in [None, Some(&[][..]), Some(&["*"][..])] {
        assert_eq!(announced_drives(&resources(true, letters, false)), all);
    }
}

#[test]
fn drives_and_printers_are_independent() {
    let drives = backend_factory(&resources(true, None, false))
        .unwrap()
        .unwrap();
    assert_eq!(drives.printer_redirection().selection(), None);
    assert!(product(&resources(true, None, false)).printers().is_empty());

    let printers = backend_factory(&resources(false, Some(&["*"]), true))
        .unwrap()
        .unwrap();
    assert_eq!(
        printers.printer_redirection().selection(),
        Some(&WindowsPrinterSelection::All)
    );
    assert!(announced_drives(&resources(false, Some(&["*"]), true)).is_empty());
}

#[test]
fn saved_drive_letters_are_normalized() {
    let parse = |letters: &[&str]| {
        selected_drives(Some(
            &letters.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
        ))
    };
    assert_eq!(
        parse(&["c", "D:", r" e:\ "]),
        Some(BTreeSet::from(['C', 'D', 'E']))
    );
    assert_eq!(parse(&["D:", "*"]), None);
    assert_eq!(parse(&["DynamicDrives"]), Some(BTreeSet::new()));
}

#[test]
fn toggling_a_drive_leaves_all_and_builds_a_choice() {
    let only_d = toggle_drive(None, 'D');
    assert_eq!(only_d, ["D:"]);
    let both = toggle_drive(Some(&only_d), 'C');
    assert_eq!(both, ["C:", "D:"]);
    assert_eq!(toggle_drive(Some(&both), 'D'), ["C:"]);
    assert!(toggle_drive(Some(&only_d), 'D').is_empty());
}

/// Clica nos botões de unidade do editor e confere a escolha guardada no formulário.
#[gpui_kit::test]
fn drive_buttons_change_the_choice(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let settings = serde_json::json!({ "autoCheckPing": false, "autoCheckUpdates": false });
    std::fs::write(dir.path().join("settings.json"), settings.to_string()).unwrap();
    let storage = Arc::new(StorageService::with_dir(dir.path().to_path_buf()));
    let conn = serde_json::from_value(serde_json::json!({
        "id": "teste", "name": "Teste", "host": "10.20.30.40",
        "resources": { "redirectDrives": true },
    }))
    .unwrap();

    cx.update(gpui_kit::init);
    let (tx, rx) = async_channel::unbounded();
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut app = RdpManagerApp::new(storage, tx, None, rx, CliArgs::default(), window, cx);
        app.open_edit_connection_modal(conn, window, cx);
        app.connection_modal.as_mut().unwrap().active_tab = ConnectionTab::Resources;
        app
    });
    let click = |cx: &mut VisualTestContext, label: String| {
        cx.run_until_parked();
        cx.update(|window, cx| drop(window.draw(cx)));
        let selector: &'static str = format!("drive-{label}").leak();
        let bounds = cx.debug_bounds(selector).expect("botão da unidade visível");
        cx.simulate_click(bounds.center(), Modifiers::default());
        app.read_with(cx, |app, _| {
            let modal = app.connection_modal.as_ref().unwrap();
            (modal.redirect_drives, modal.drives_to_redirect.clone())
        })
    };

    let system = system_drive();
    let only_system = (true, Some(vec![system.clone()]));
    assert_eq!(click(cx, system.clone()), only_system);
    assert_eq!(click(cx, "Todas".into()), (true, None));
    assert_eq!(click(cx, system.clone()), only_system);
    // Retirar a última unidade desativa a opção, em vez de voltar a compartilhar todas.
    assert_eq!(click(cx, system), (false, None));
}

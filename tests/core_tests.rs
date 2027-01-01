use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;

use aes_gcm::aead::AeadInPlace;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use ironrdp_pdu::input::fast_path::FastPathInputEvent;
use scrypt::{Params as ScryptParams, scrypt};
use tempfile::TempDir;

use windows_rdp_manager::models::{
    AppSettings, AutoConnectMode, DEFAULT_RDP_PORT, RdpConnection, RdpDisplayConfig,
    RdpExperience, RdpGateway, RdpLocalResources, ScreenMode,
};
use windows_rdp_manager::platform::keyboard_hook;
use windows_rdp_manager::services::audio::SessionAudioControl;
use windows_rdp_manager::services::certificate_trust::CertificateTrust;
use windows_rdp_manager::services::crypto;
use windows_rdp_manager::services::ironrdp_session;
use windows_rdp_manager::services::ping;
use windows_rdp_manager::services::storage::StorageService;
use windows_rdp_manager::ui::app::{GROUP_ALL, GROUP_FAVORITES};
use windows_rdp_manager::ui::connection_grid::filter_and_sort_connections;

fn sample_connection(id: &str, name: &str, host: &str) -> RdpConnection {
    RdpConnection {
        id: id.to_string(),
        name: name.to_string(),
        group: "Produção".to_string(),
        host: host.to_string(),
        port: DEFAULT_RDP_PORT,
        username: "Administrator".to_string(),
        domain: Some("CORP".to_string()),
        encrypted_password: None,
        password: None,
        has_password: None,
        notes: Some("Servidor crítico".to_string()),
        tags: vec!["teste".to_string(), "lab".to_string()],
        is_favorite: true,
        is_inactive: false,
        created_at: 1_700_000_000_000,
        updated_at: 1_700_000_000_000,
        last_connected_at: None,
        display: RdpDisplayConfig {
            screen_mode: ScreenMode::Fullscreen,
            width: None,
            height: None,
            smart_sizing: true,
            scaling_mode: None,
            use_multimon: true,
            color_depth: Some(32),
        },
        resources: RdpLocalResources {
            redirect_clipboard: true,
            redirect_printers: false,
            redirect_drives: true,
            drives_to_redirect: Some(vec!["*".to_string()]),
            audio_mode: 0,
            audio_capture: false,
        },
        experience: RdpExperience {
            connection_type: 7,
            enable_wallpaper: true,
            enable_font_smoothing: true,
            enable_desktop_composition: true,
            enable_theme: true,
            admin_console: true,
        },
        gateway: Some(RdpGateway {
            enabled: true,
            hostname: "gw.corp.local".to_string(),
            username: Some("gwuser".to_string()),
            usage_method: 1,
        }),
        auto_connect: false,
        auto_connect_mode: AutoConnectMode::default(),
    }
}

#[test]
fn auto_connect_mode_serde_defaults_and_roundtrip() {
    for mode in [
        AutoConnectMode::ProfileDefault,
        AutoConnectMode::Tab,
        AutoConnectMode::Fullscreen,
        AutoConnectMode::Detached,
    ] {
        let mut conn = sample_connection("auto-1", "Auto Server", "10.0.0.5");
        conn.auto_connect = true;
        conn.auto_connect_mode = mode;

        let json = serde_json::to_string(&conn).unwrap();
        let decoded: RdpConnection = serde_json::from_str(&json).unwrap();
        assert!(decoded.auto_connect);
        assert_eq!(decoded.auto_connect_mode, mode);
    }

    // Backwards compatibility with legacy JSON containing removed `launchMode` and lacking `autoConnect`
    let mut legacy_value = serde_json::to_value(sample_connection("legacy-1", "Legacy", "10.0.0.9")).unwrap();
    let obj = legacy_value.as_object_mut().unwrap();
    obj.remove("autoConnect");
    obj.remove("autoConnectMode");
    obj.insert("launchMode".to_string(), serde_json::json!("direct"));

    let decoded_legacy: RdpConnection = serde_json::from_value(legacy_value).unwrap();
    assert!(!decoded_legacy.auto_connect);
    assert_eq!(decoded_legacy.auto_connect_mode, AutoConnectMode::ProfileDefault);
}

#[test]
fn ironrdp_desktop_size_and_config_mapping() {
    let mut conn = sample_connection("iron-1", "Servidor IronRDP", "10.20.30.40");
    conn.port = 13389;
    conn.display.screen_mode = ScreenMode::Windowed;
    conn.display.smart_sizing = false;

    // Smart sizing off tracks viewport clamped to even numbers >= 320x200
    assert_eq!(
        ironrdp_session::resolve_initial_desktop_size(&conn, (1367, 769)),
        (1366, 768)
    );

    // Custom dimensions apply when screen_mode == ScreenMode::Custom
    conn.display.screen_mode = ScreenMode::Custom;
    conn.display.width = Some(1441);
    conn.display.height = Some(901);
    assert_eq!(
        ironrdp_session::resolve_initial_desktop_size(&conn, (1024, 700)),
        (1440, 900)
    );

    // Fullscreen always adopts the active monitor/viewport dimensions
    conn.display.screen_mode = ScreenMode::Fullscreen;
    assert_eq!(
        ironrdp_session::resolve_initial_desktop_size(&conn, (1920, 1080)),
        (1920, 1080)
    );

    let config = ironrdp_session::build_ironrdp_config(
        &conn,
        "Secret#123",
        (1920, 1080),
        &SessionAudioControl::new(false),
        Arc::new(|_, _, _| false),
    )
    .unwrap();
    assert_eq!(
        config.certificate_validation(),
        ironrdp_tls::CertificateValidation::Strict
    );
    assert!(config.certificate_validation_callback().is_some());
    assert_eq!(config.connector().desktop_size.width, 1920);
    assert_eq!(config.connector().desktop_size.height, 1080);
    assert!(config.connector().autologon);
    assert_eq!(config.destination().name(), "10.20.30.40");
    assert_eq!(config.destination().port(), 13389);
}

#[test]
fn ironrdp_keystroke_translation() {
    let down_a = ironrdp_session::keystroke_to_rdp_input("a", Some("a"), true);
    assert!(matches!(
        down_a.as_slice(),
        [FastPathInputEvent::KeyboardEvent(_, 0x1E)]
    ));

    let enter = ironrdp_session::keystroke_to_rdp_input("enter", None, true);
    assert!(matches!(
        enter.as_slice(),
        [FastPathInputEvent::KeyboardEvent(_, 0x1C)]
    ));

    let arrow_right = ironrdp_session::keystroke_to_rdp_input("right", None, true);
    assert!(matches!(
        arrow_right.as_slice(),
        [FastPathInputEvent::KeyboardEvent(_, 0x4D)]
    ));

    let unicode = ironrdp_session::keystroke_to_rdp_input("unknown", Some("ç"), true);
    assert!(matches!(
        unicode.as_slice(),
        [FastPathInputEvent::UnicodeKeyboardEvent(_, _)]
    ));
}

#[test]
fn keyboard_hook_scancode_translation() {
    assert_eq!(keyboard_hook::translate_ll_key(0x5B, 0x5B, 1), Some((0x5B, true)));
    assert_eq!(keyboard_hook::translate_ll_key(0x5C, 0x5C, 1), Some((0x5C, true)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA0, 0x2A, 0), Some((0x2A, false)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA1, 0x36, 1), Some((0x36, false)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA2, 0x1D, 0), Some((0x1D, false)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA3, 0x1D, 1), Some((0x1D, true)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA4, 0x38, 0), Some((0x38, false)));
    assert_eq!(keyboard_hook::translate_ll_key(0xA5, 0x38, 1), Some((0x38, true)));
    assert_eq!(keyboard_hook::translate_ll_key(0x2C, 0x37, 0), Some((0x37, true)));
    assert_eq!(keyboard_hook::translate_ll_key(0x09, 0x0F, 0), Some((0x0F, false)));
}

#[test]
fn dpapi_roundtrip_and_legacy_fallback() {
    let secret = "SuperSecretPassword!@#123çãõ";
    let enc = crypto::encrypt_dpapi(secret).expect("DPAPI encrypt deve funcionar no Windows");
    assert!(enc.starts_with("dpapi:"));

    let dec = crypto::decrypt_dpapi(&enc).expect("DPAPI decrypt deve funcionar");
    assert_eq!(dec.as_str(), secret);

    assert_eq!(crypto::decrypt_dpapi("").unwrap().as_str(), "");
    assert_eq!(crypto::decrypt_dpapi("unknown:abc").unwrap().as_str(), "");

    // Senhas gravadas pelo Electron (prefixo v10) retornam orientação de migração via .rdpbackup
    let v10_err = crypto::decrypt_dpapi("dpapi:djEwYWJj").unwrap_err().to_string();
    assert!(v10_err.contains(".rdpbackup"));

    // Monta um valor no formato legado fallback:<iv_hex>:<tag_hex>:<ct_hex>
    let computer_name = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "rdp-manager-local".to_string());
    let mut key = [0u8; 32];
    let params = ScryptParams::new(14, 8, 1, 32).unwrap();
    scrypt(computer_name.as_bytes(), b"rdp-salt-2025", &params, &mut key).unwrap();

    let iv = [7u8; 12];
    let mut buf = secret.as_bytes().to_vec();
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(&iv), b"", &mut buf)
        .unwrap();
    let legacy = format!(
        "fallback:{}:{}:{}",
        hex::encode(iv),
        hex::encode(tag),
        hex::encode(&buf)
    );

    let dec_legacy = crypto::decrypt_dpapi(&legacy).expect("fallback decrypt deve funcionar");
    assert_eq!(dec_legacy.as_str(), secret);
}

#[test]
fn backup_aes_gcm_roundtrip_and_node_interop() {
    #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
    struct Dummy {
        server: String,
        password: String,
    }

    let secret_data = Dummy {
        server: "prod-01".to_string(),
        password: "SuperSecretPassword!@#123".to_string(),
    };
    let master_pass = "MinhaSenhaMestraForte2025";

    let rust_payload = crypto::export_with_password(&secret_data, master_pass).unwrap();
    assert!(rust_payload.contains(r#""version":"2.0""#));
    assert!(rust_payload.contains(r#""algorithm":"argon2id""#));
    let rust_decoded: Dummy = crypto::import_with_password(&rust_payload, master_pass).unwrap();
    assert_eq!(rust_decoded, secret_data);

    // Senha errada deve falhar
    assert!(crypto::import_with_password::<Dummy>(&rust_payload, "Errada123").is_err());

    // Parâmetros Argon2id abusivos em arquivo malicioso devem ser rejeitados
    let malicious_v2 = rust_payload.replace(r#""m_cost":65536"#, r#""m_cost":999999999"#);
    assert!(crypto::import_with_password::<Dummy>(&malicious_v2, master_pass).is_err());

    // Retrocompatibilidade com backups legados v1.0 (PBKDF2-SHA256 + AES-256-GCM do Electron/v1)
    if let Ok(output) = Command::new("node")
        .arg("-e")
        .arg(
            r#"
const crypto = require('crypto');
const pass = process.argv[1];
const salt = crypto.randomBytes(16);
const iv = crypto.randomBytes(12);
const key = crypto.pbkdf2Sync(pass, salt, 100000, 32, 'sha256');
const cipher = crypto.createCipheriv('aes-256-gcm', key, iv);
let enc = cipher.update(JSON.stringify({ server: 'node-01', password: 'NodePassword!99' }), 'utf8', 'hex');
enc += cipher.final('hex');
console.log(JSON.stringify({ salt: salt.toString('hex'), iv: iv.toString('hex'), tag: cipher.getAuthTag().toString('hex'), data: enc, version: '1.0' }));
"#,
        )
        .arg(master_pass)
        .output()
    {
        assert!(
            output.status.success(),
            "Node.js falhou ao gerar backup v1.0: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node_payload = String::from_utf8(output.stdout).unwrap();
        let from_node: Dummy = crypto::import_with_password(node_payload.trim(), master_pass)
            .expect("Rust deve descriptografar backup legado v1.0 gerado pelo Node/Electron");
        assert_eq!(from_node.server, "node-01");
        assert_eq!(from_node.password, "NodePassword!99");
    }
}

#[test]
fn storage_service_crud_and_migrations() {
    let dir = TempDir::new().unwrap();
    let storage = StorageService::with_dir(dir.path().to_path_buf());

    // 1. Save with plaintext password -> encrypted via DPAPI, redacted on list
    let mut conn = sample_connection("srv-1", "Servidor 1", "10.0.0.10");
    conn.password = Some("MinhaSenha123!".to_string());
    let saved = storage.save_connection(conn).unwrap();
    assert_eq!(saved.has_password, Some(true));
    assert!(saved.password.is_none());
    assert!(
        saved
            .encrypted_password
            .as_deref()
            .is_some_and(|s| s.starts_with("dpapi:"))
    );

    let list = storage.get_connections();
    assert_eq!(list.len(), 1);
    assert!(list[0].password.is_none());
    assert_eq!(list[0].has_password, Some(true));
    assert_eq!(
        storage.get_decrypted_password("srv-1").unwrap().as_str(),
        "MinhaSenha123!"
    );

    // 2. Save without password preserves existing encrypted password
    let mut edit = list[0].clone();
    edit.name = "Servidor 1 Editado".to_string();
    edit.password = None;
    storage.save_connection(edit).unwrap();
    assert_eq!(
        storage.get_decrypted_password("srv-1").unwrap().as_str(),
        "MinhaSenha123!"
    );

    // 3. Export & Import into a fresh StorageService
    let backup = storage.export_connections("MasterKey#2026").unwrap();
    let dir2 = TempDir::new().unwrap();
    let storage2 = StorageService::with_dir(dir2.path().to_path_buf());
    let imported = storage2
        .import_connections(&backup, "MasterKey#2026")
        .unwrap();
    assert_eq!(imported, 1);
    assert_eq!(
        storage2.get_decrypted_password("srv-1").unwrap().as_str(),
        "MinhaSenha123!"
    );

    // 4. Legacy settings JSON with removed launchMode fields still deserializes cleanly
    let legacy_settings = r#"{"defaultLaunchMode":"direct","launchModeVersion":1,"minimizeToTray":false}"#;
    std::fs::write(dir2.path().join("settings.json"), legacy_settings).unwrap();
    let migrated: AppSettings = storage2.get_settings();
    assert!(!migrated.minimize_to_tray);

    // 5. Delete
    assert!(storage.delete_connection("srv-1").unwrap());
    assert!(storage.get_connections().is_empty());
}

#[test]
fn ping_service_local_listener_and_closed_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let res_up = ping::check_port("127.0.0.1", port, 1000);
    assert!(res_up.online);
    assert!(res_up.latency_ms.is_some());

    drop(listener);
    let res_down = ping::check_port("127.0.0.1", port, 500);
    assert!(!res_down.online);
}

#[test]
fn filter_and_sort_favorites_first_and_natural_order() {
    let mut c1 = sample_connection("1", "Server 10", "10.0.0.10");
    c1.is_favorite = false;
    c1.group = "Infra".to_string();

    let mut c2 = sample_connection("2", "Server 2", "10.0.0.2");
    c2.is_favorite = false;
    c2.group = "Infra".to_string();

    let mut c3 = sample_connection("3", "Zebra Prod", "10.0.0.3");
    c3.is_favorite = true;
    c3.group = "Produção".to_string();

    let all = vec![c1, c2, c3];
    let sorted = filter_and_sort_connections(&all, GROUP_ALL, None, "");
    let names: Vec<&str> = sorted.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["Zebra Prod", "Server 2", "Server 10"]);

    let favs = filter_and_sort_connections(&all, GROUP_FAVORITES, None, "");
    assert_eq!(favs.len(), 1);
    assert_eq!(favs[0].id, "3");

    let filtered = filter_and_sort_connections(&all, "Infra", Some("lab"), "10.0.0.2");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "2");

    // Inactive connections sort after active ones even if marked favorite
    let mut c4 = sample_connection("4", "Alpha Inactive", "10.0.0.4");
    c4.is_favorite = true;
    c4.is_inactive = true;
    let with_inactive = vec![c4, all[0].clone(), all[1].clone(), all[2].clone()];
    let sorted_with_inactive = filter_and_sort_connections(&with_inactive, GROUP_ALL, None, "");
    let names_with_inactive: Vec<&str> = sorted_with_inactive.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names_with_inactive,
        vec!["Zebra Prod", "Server 2", "Server 10", "Alpha Inactive"]
    );
}

#[test]
fn is_inactive_serde_defaults_and_roundtrip() {
    let mut conn = sample_connection("inact-1", "Desativado", "10.0.0.99");
    conn.is_inactive = true;

    let json = serde_json::to_string(&conn).unwrap();
    assert!(json.contains(r#""isInactive":true"#));
    let decoded: RdpConnection = serde_json::from_str(&json).unwrap();
    assert!(decoded.is_inactive);

    let mut legacy_value = serde_json::to_value(conn).unwrap();
    legacy_value.as_object_mut().unwrap().remove("isInactive");
    let decoded_legacy: RdpConnection = serde_json::from_value(legacy_value).unwrap();
    assert!(!decoded_legacy.is_inactive);
}

#[test]
#[ignore = "Requer container local rdp-test ativo em 127.0.0.1:13389 e env RDP_TEST_PASSWORD"]
fn live_rdp_test_server_handshake_and_frames() {
    use std::time::{Duration, Instant};
    use windows_rdp_manager::services::ironrdp_session::SessionEvent;

    let host = std::env::var("RDP_TEST_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("RDP_TEST_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(13389);
    let user = std::env::var("RDP_TEST_USER").unwrap_or_else(|_| "tester".to_string());
    let password = std::env::var("RDP_TEST_PASSWORD")
        .expect("Defina RDP_TEST_PASSWORD para rodar o teste live contra rdp-test");
    let out_png = std::env::var("RDP_TEST_OUT_PNG").ok();

    let mut conn = sample_connection("rdp-test-live", "RDP Test Live", &host);
    conn.port = port;
    conn.username = user;
    conn.domain = None;
    conn.gateway = None;
    conn.display.screen_mode = ScreenMode::Windowed;
    conn.display.smart_sizing = false;

    // O certificado do container é autoassinado: a primeira tentativa precisa ser recusada.
    let dir = tempfile::tempdir().unwrap();
    let trust = CertificateTrust::new(Arc::new(StorageService::with_dir(dir.path().into())));
    let (_handle, rx) = ironrdp_session::spawn_session(
        &conn,
        &password,
        (1280, 720),
        &SessionAudioControl::new(false),
        &trust,
    )
    .expect("spawn_session");
    match rx.recv_blocking() {
        Ok(SessionEvent::UntrustedCertificate(certificate)) => {
            eprintln!("[rdp-test] {certificate:?}");
            trust.trust(&certificate).unwrap();
        }
        other => panic!("esperava o aviso de certificado, veio {other:?}"),
    }

    let t0 = Instant::now();
    let (handle, rx) =
        ironrdp_session::spawn_session(
            &conn,
            &password,
            (1280, 720),
            &SessionAudioControl::new(false),
            &trust,
        )
        .expect("spawn_session");

    let mut frame_count = 0usize;
    let mut first_frame_at: Option<Instant> = None;
    let mut resize_sent_at: Option<Instant> = None;
    let mut last_frame: Option<(Vec<u8>, u32, u32)> = None;
    let mut observed_sizes: Vec<(u32, u32)> = Vec::new();
    let mut failure: Option<String> = None;

    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(SessionEvent::Frame { bgra, width, height }) => {
                frame_count += 1;
                if first_frame_at.is_none() {
                    let now = Instant::now();
                    first_frame_at = Some(now);
                    eprintln!(
                        "[rdp-test] first frame in {} ms: {}x{}",
                        now.duration_since(t0).as_millis(),
                        width,
                        height
                    );
                    handle.send_mouse_move(160, 120);
                    let events =
                        ironrdp_session::keystroke_to_rdp_input("l", Some("l"), true);
                    handle.send_fastpath(events);
                    let events_up =
                        ironrdp_session::keystroke_to_rdp_input("l", Some("l"), false);
                    handle.send_fastpath(events_up);
                }
                if observed_sizes.last().copied() != Some((width, height)) {
                    observed_sizes.push((width, height));
                    eprintln!("[rdp-test] frame size changed -> {}x{}", width, height);
                }
                last_frame = Some((bgra, width, height));
            }
            Ok(SessionEvent::Pointer(_)) => {}
            Ok(SessionEvent::UntrustedCertificate(certificate)) => {
                failure = Some(format!("certificado recusado de novo: {certificate:?}"));
                break;
            }
            Ok(SessionEvent::Disconnected(reason)) => {
                failure = Some(reason);
                break;
            }
            Err(async_channel::TryRecvError::Empty) => {
                if let Some(first_at) = first_frame_at {
                    if resize_sent_at.is_none() && first_at.elapsed() >= Duration::from_millis(1200)
                    {
                        eprintln!("[rdp-test] sending Display Control resize -> 1024x640");
                        handle.send_resize(1024, 640, 100);
                        resize_sent_at = Some(Instant::now());
                    }
                    if let Some(res_at) = resize_sent_at
                        && res_at.elapsed() >= Duration::from_millis(2500)
                    {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(async_channel::TryRecvError::Closed) => break,
        }
    }

    handle.disconnect();
    let disconnect_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < disconnect_deadline {
        if let Ok(SessionEvent::Disconnected(reason)) = rx.try_recv() {
            eprintln!("[rdp-test] disconnected cleanly: {reason}");
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    if let Some(reason) = failure {
        panic!("Sessão IronRDP desconectou inesperadamente: {reason}");
    }
    assert!(
        frame_count >= 1,
        "Nenhum frame recebido do rdp-test em {}:{port}",
        host
    );

    let (bgra, width, height) = last_frame.expect("deve ter pelo menos 1 frame");
    let non_black = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
        .count();
    eprintln!(
        "[rdp-test] total frames={frame_count}, final={}x{}, sizes={observed_sizes:?}, non_black_pixels={non_black}",
        width, height
    );
    assert!(
        non_black > 500,
        "Frame capturado parece todo preto (non_black={non_black})"
    );

    if let Some(path) = out_png {
        // Convert GPUI BGRA byte buffer back to RGBA before encoding PNG for inspection
        let mut rgba = Vec::with_capacity(bgra.len());
        for px in bgra.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        let img = image::RgbaImage::from_raw(width, height, rgba).expect("valid frame dimensions");
        if let Some(parent) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        img.save(&path).expect("save PNG frame");
        eprintln!("[rdp-test] saved frame PNG to {path}");
    }
}

#[test]
fn capture_screenshot_and_avi_recording() {
    use std::sync::Arc;
    use windows_rdp_manager::services::capture::{
        CaptureRegion, SessionRecorder, save_screenshot_and_copy,
    };

    let dir = TempDir::new().unwrap();
    let (w, h) = (64u32, 48u32);
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for px in bgra.chunks_exact_mut(4) {
        px[0] = 200; // B
        px[1] = 100; // G
        px[2] = 50;  // R
        px[3] = 255; // A
    }

    // Tela inteira
    let png_path =
        save_screenshot_and_copy(&bgra, w, h, None, "Servidor: Prod/01", dir.path()).unwrap();
    assert!(png_path.exists());
    let decoded_full = image::open(&png_path).unwrap();
    assert_eq!((decoded_full.width(), decoded_full.height()), (w, h));

    // Área selecionada (recorte 32x20)
    let region = CaptureRegion {
        x: 10,
        y: 8,
        width: 32,
        height: 20,
    };
    let crop_path = save_screenshot_and_copy(
        &bgra,
        w,
        h,
        Some(region),
        "Servidor: Prod/01",
        dir.path(),
    )
    .unwrap();
    assert!(crop_path.exists());
    let decoded_crop = image::open(&crop_path).unwrap();
    assert_eq!((decoded_crop.width(), decoded_crop.height()), (32, 20));

    // Gravação AVI recortada
    let rec = SessionRecorder::start(
        Arc::new(bgra),
        w,
        h,
        Some(region),
        "Servidor: Prod/01",
        dir.path(),
    )
    .unwrap();
    assert_eq!(rec.region(), Some(region));
    std::thread::sleep(std::time::Duration::from_millis(250));
    let (avi_path, frames) = rec.stop().unwrap();
    assert!(avi_path.exists());
    assert!(frames >= 2, "esperava ao menos 2 frames gravados, obteve {frames}");

    let avi_bytes = std::fs::read(&avi_path).unwrap();
    assert_eq!(&avi_bytes[..4], b"RIFF");
    assert_eq!(&avi_bytes[8..12], b"AVI ");
    assert!(avi_bytes.windows(4).any(|w| w == b"MJPG"));
    assert!(avi_bytes.windows(4).any(|w| w == b"idx1"));
}

#[test]
fn updater_semver_and_asset_selection() {
    use windows_rdp_manager::services::updater::{
        GithubAsset, format_bytes, is_newer_version, is_valid_download_url, parse_semver,
        select_release_asset,
    };

    assert_eq!(parse_semver("1.6.7"), Some((1, 6, 7)));
    assert_eq!(parse_semver("v1.6.8"), Some((1, 6, 8)));
    assert_eq!(parse_semver("V2.0.0-rc.1"), Some((2, 0, 0)));
    assert_eq!(parse_semver("1.7"), Some((1, 7, 0)));
    assert_eq!(parse_semver("invalid"), None);

    assert!(is_newer_version("1.6.7", "v1.6.8"));
    assert!(is_newer_version("1.6.7", "1.10.0"));
    assert!(is_newer_version("1.6.7", "2.0.0"));
    assert!(!is_newer_version("1.6.7", "v1.6.7"));
    assert!(!is_newer_version("1.6.8", "v1.6.7"));

    assert!(is_valid_download_url(
        "https://github.com/vluzrmos/windows-rdp-manager/releases/download/v1.6.8/app.exe"
    ));
    assert!(!is_valid_download_url(
        "https://evil.example.com/releases/download/v1.6.8/app.exe"
    ));

    let assets = vec![
        GithubAsset {
            name: "Windows-RDP-Manager-v1.6.8-build42-win-x64-setup.exe".into(),
            browser_download_url: "https://github.com/vluzrmos/windows-rdp-manager/releases/download/v1.6.8/Windows-RDP-Manager-v1.6.8-build42-win-x64-setup.exe".into(),
            size: 15_000_000,
        },
        GithubAsset {
            name: "Windows-RDP-Manager-v1.6.8-build42-win-x64.exe".into(),
            browser_download_url: "https://github.com/vluzrmos/windows-rdp-manager/releases/download/v1.6.8/Windows-RDP-Manager-v1.6.8-build42-win-x64.exe".into(),
            size: 14_000_000,
        },
        GithubAsset {
            name: "malicious-setup.exe".into(),
            browser_download_url: "https://evil.example.com/malicious-setup.exe".into(),
            size: 1000,
        },
    ];

    let (setup_asset, is_installer) = select_release_asset(&assets, true).unwrap();
    assert!(is_installer);
    assert!(setup_asset.name.ends_with("-setup.exe"));

    let (standalone_asset, is_installer) = select_release_asset(&assets, false).unwrap();
    assert!(!is_installer);
    assert!(standalone_asset.name.ends_with("-win-x64.exe"));

    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2 KB");
    assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
}

#[test]
fn updater_extract_tag_from_location() {
    use windows_rdp_manager::services::updater::extract_tag_from_location;

    let base = "https://github.com/vluzrmos/windows-rdp-manager/releases/tag/";
    assert_eq!(
        extract_tag_from_location(&format!("{base}v1.6.15")).as_deref(),
        Some("v1.6.15")
    );
    assert_eq!(
        extract_tag_from_location(&format!("{base}v1.6.15/")).as_deref(),
        Some("v1.6.15")
    );
    assert_eq!(
        extract_tag_from_location(&format!("{base}v1.6.15?foo=bar")).as_deref(),
        Some("v1.6.15")
    );
    assert_eq!(
        extract_tag_from_location(&format!("{base}v1.6.15#notes")).as_deref(),
        Some("v1.6.15")
    );
    assert_eq!(
        extract_tag_from_location(&format!("{base}v1.6.15/?a=1#b")).as_deref(),
        Some("v1.6.15")
    );
    // Location relativo também é aceito
    assert_eq!(
        extract_tag_from_location("/vluzrmos/windows-rdp-manager/releases/tag/v2.0.0").as_deref(),
        Some("v2.0.0")
    );

    // Sem /releases/tag/ (ex.: repositório sem releases redireciona para /releases)
    assert_eq!(
        extract_tag_from_location("https://github.com/vluzrmos/windows-rdp-manager/releases"),
        None
    );
    assert_eq!(extract_tag_from_location("https://github.com/login"), None);
    assert_eq!(extract_tag_from_location(base), None);
    assert_eq!(extract_tag_from_location(&format!("{base}?x=1")), None);
    // Tag com caracteres inválidos é rejeitada (evita injeção na URL de download)
    assert_eq!(extract_tag_from_location(&format!("{base}v1/../evil")), None);
    assert_eq!(extract_tag_from_location(&format!("{base}v1%2F..")), None);
}

#[test]
fn updater_fallback_download_url() {
    use windows_rdp_manager::services::updater::{
        STABLE_SETUP_ASSET_NAME, STABLE_STANDALONE_ASSET_NAME, fallback_asset_name,
        fallback_download_url, fallback_release_info, is_valid_download_url,
    };

    assert_eq!(fallback_asset_name(true), STABLE_SETUP_ASSET_NAME);
    assert_eq!(fallback_asset_name(false), STABLE_STANDALONE_ASSET_NAME);
    assert_eq!(
        fallback_download_url("v1.6.15", "Windows-RDP-Manager-win-x64-setup.exe"),
        "https://github.com/vluzrmos/windows-rdp-manager/releases/download/v1.6.15/Windows-RDP-Manager-win-x64-setup.exe"
    );

    let rel = fallback_release_info("v1.6.15", true);
    assert_eq!(rel.version, "1.6.15");
    assert_eq!(rel.tag_name, "v1.6.15");
    assert_eq!(rel.name, "v1.6.15");
    assert!(rel.is_installer);
    assert_eq!(rel.asset_name, STABLE_SETUP_ASSET_NAME);
    assert_eq!(rel.asset_size, 0);
    assert!(rel.notes.is_empty());
    assert!(is_valid_download_url(&rel.download_url));
    assert_eq!(
        rel.html_url,
        "https://github.com/vluzrmos/windows-rdp-manager/releases/tag/v1.6.15"
    );

    let standalone = fallback_release_info("v1.6.15", false);
    assert!(!standalone.is_installer);
    assert!(standalone.download_url.ends_with("/v1.6.15/Windows-RDP-Manager-win-x64.exe"));
}

#[test]
fn updater_auto_check_schedule() {
    use windows_rdp_manager::models::UpdateCheckState;
    use windows_rdp_manager::services::updater::{
        UPDATE_CHECK_INTERVAL_SECS, should_auto_check, startup_check_delay_secs,
    };

    assert_eq!(UPDATE_CHECK_INTERVAL_SECS, 43_200);
    let now = 1_800_000_000;

    // Nunca checou → checa
    assert!(should_auto_check(&UpdateCheckState::default(), now));

    let mut state = UpdateCheckState {
        last_update_check: now - 43_199,
        ..Default::default()
    };
    assert!(!should_auto_check(&state, now));
    state.last_update_check = now - 43_200;
    assert!(should_auto_check(&state, now));

    // Backoff ativo bloqueia mesmo com a janela expirada
    state.update_backoff_until = now + 1;
    assert!(!should_auto_check(&state, now));
    state.update_backoff_until = now;
    assert!(should_auto_check(&state, now));

    // Relógio voltou (última checagem "no futuro") → não fica travado
    state.last_update_check = now + 10_000;
    assert!(should_auto_check(&state, now));

    // Jitter de startup: 45s + (pid % 60)s
    assert_eq!(startup_check_delay_secs(0), 45);
    assert_eq!(startup_check_delay_secs(59), 104);
    assert_eq!(startup_check_delay_secs(60), 45);
    assert_eq!(startup_check_delay_secs(1234), 45 + 34);

    // Persistência e compatibilidade com arquivo ausente/legado
    let dir = TempDir::new().unwrap();
    let storage = StorageService::with_dir(dir.path().to_path_buf());
    assert_eq!(storage.get_update_check_state(), UpdateCheckState::default());
    let saved = UpdateCheckState {
        last_update_check: now,
        last_update_etag: Some("W/\"abc\"".into()),
        update_backoff_until: now + 3600,
        cached_release: None,
    };
    storage.save_update_check_state(&saved).unwrap();
    assert_eq!(storage.get_update_check_state(), saved);
    let raw = std::fs::read_to_string(dir.path().join("update_state.json")).unwrap();
    assert!(raw.contains("lastUpdateCheck"));
    assert!(raw.contains("lastUpdateEtag"));
    assert!(raw.contains("updateBackoffUntil"));
}

#[test]
fn updater_backoff_calculation() {
    use windows_rdp_manager::services::updater::compute_backoff_until;

    let now = 1_800_000_000;

    // Retry-After com clamp em 60..=86400
    assert_eq!(compute_backoff_until(now, Some("120"), None), now + 120);
    assert_eq!(compute_backoff_until(now, Some("5"), None), now + 60);
    assert_eq!(compute_backoff_until(now, Some("999999"), None), now + 86_400);
    // Retry-After tem prioridade sobre X-RateLimit-Reset
    assert_eq!(
        compute_backoff_until(now, Some("300"), Some(&(now + 1000).to_string())),
        now + 300
    );

    // X-RateLimit-Reset futuro → reset + 5
    let reset = (now + 1000).to_string();
    assert_eq!(compute_backoff_until(now, None, Some(&reset)), now + 1005);
    // ... limitado a 24h
    let far = (now + 200_000).to_string();
    assert_eq!(compute_backoff_until(now, None, Some(&far)), now + 86_400);
    // Reset no passado ou inválido é ignorado → 1h
    let past = (now - 10).to_string();
    assert_eq!(compute_backoff_until(now, None, Some(&past)), now + 3600);
    assert_eq!(compute_backoff_until(now, Some("abc"), Some("xyz")), now + 3600);

    // Sem headers → 1h
    assert_eq!(compute_backoff_until(now, None, None), now + 3600);
}

#[test]
fn settings_update_defaults_and_backwards_compat() {
    use windows_rdp_manager::models::{AppSettings, ThemePreference};

    // Default: verificação automática, atualização automática e segundo plano ativos
    let defaults = AppSettings::default();
    assert!(defaults.auto_check_updates);
    assert!(defaults.auto_update_enabled);
    assert!(defaults.auto_update_in_background);

    // JSON legado sem os campos de atualização deve deserializar com padrão true
    let legacy_json = r#"{"defaultGroup":"Prod","minimizeToTray":true}"#;
    let parsed: AppSettings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(parsed.default_group, "Prod");
    assert!(parsed.auto_check_updates);
    assert!(parsed.auto_update_enabled);
    assert!(parsed.auto_update_in_background);

    // Sem tema salvo, acompanha o Windows; a escolha sobrevive a salvar e reabrir
    assert_eq!(parsed.theme, ThemePreference::System);
    let light = AppSettings {
        theme: ThemePreference::Light,
        ..parsed
    };
    let json = serde_json::to_string(&light).unwrap();
    let reopened: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(reopened.theme, ThemePreference::Light);

    // Desativando explicitamente
    let disabled_json = r#"{
        "autoCheckUpdates": false,
        "autoUpdateEnabled": false,
        "autoUpdateInBackground": false
    }"#;
    let parsed_disabled: AppSettings = serde_json::from_str(disabled_json).unwrap();
    assert!(!parsed_disabled.auto_check_updates);
    assert!(!parsed_disabled.auto_update_enabled);
    assert!(!parsed_disabled.auto_update_in_background);
}

#[test]
fn updater_spawn_hidden_powershell_executes_script() {
    use windows_rdp_manager::services::updater::spawn_hidden_powershell;

    let dir = TempDir::new().unwrap();
    let marker = dir.path().join("ok.txt");
    let script = dir.path().join("test.ps1");
    let content = format!(
        "\u{FEFF}Set-Content -LiteralPath '{}' -Value 'updated'",
        marker.to_string_lossy().replace('\'', "''")
    );
    std::fs::write(&script, content).unwrap();

    spawn_hidden_powershell(&script).unwrap();

    let mut found = false;
    // Prazo folgado: iniciar o PowerShell pode levar vários segundos no CI.
    for _ in 0..300 {
        if marker.is_file() {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(found, "script PowerShell oculto não executou no prazo esperado");
    assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), "updated");
}

#[test]
#[ignore = "Requer acesso à internet (API pública do GitHub)"]
fn live_github_update_check() {
    use windows_rdp_manager::models::UpdateCheckState;
    use windows_rdp_manager::services::updater::{check_latest_release, now_unix_secs};

    let mut state = UpdateCheckState::default();
    let res = check_latest_release("1.0.0", &mut state, now_unix_secs())
        .expect("consulta ao GitHub deve funcionar");
    let rel = res.expect("deve encontrar um release mais novo que 1.0.0");
    println!("Found release: {} ({})", rel.tag_name, rel.asset_name);
    assert!(!rel.version.is_empty());
    assert!(rel.download_url.starts_with("https://github.com/vluzrmos/windows-rdp-manager/releases/download/"));
}

#[test]
fn tls_client_config_builder_does_not_panic_with_multiple_providers() {
    // Regressão: com ring + aws-lc-rs compilados, ClientConfig::builder()
    // entra em pânico sem provedor padrão (quebrava o handshake TLS do RDP).
    windows_rdp_manager::services::ensure_tls_crypto_provider();
    windows_rdp_manager::services::ensure_tls_crypto_provider();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    let _ = rustls::ClientConfig::builder();
}

#[cfg(debug_assertions)]
#[test]
fn dev_build_never_uses_installed_app_identity() {
    use windows_rdp_manager::platform::app_identity;

    let storage = StorageService::default_user_data();
    assert!(storage.data_dir().ends_with("windows-rdp-manager-dev"));
    assert_ne!(app_identity::APP_USER_MODEL_ID, "br.com.vluzrmos.windowsrdpmanager");
    let (mutex, pipe, autostart) = unsafe {
        (
            app_identity::MUTEX_NAME.to_string().unwrap(),
            app_identity::PIPE_NAME.to_string().unwrap(),
            app_identity::AUTOSTART_VALUE_NAME.to_string().unwrap(),
        )
    };
    assert!(mutex.contains(".dev."));
    assert!(pipe.contains(".dev."));
    assert_ne!(autostart, "Windows RDP Manager");
}

#[test]
fn always_dock_overrides_profile_and_auto_connect_modes() {
    use AutoConnectMode::*;
    let modes = [ProfileDefault, Tab, Fullscreen, Detached];
    let screens = [ScreenMode::Fullscreen, ScreenMode::Custom, ScreenMode::Windowed];
    for mode in modes {
        for screen in screens {
            assert_eq!(mode.resolve(screen, true), Tab);
        }
    }

    // Desligada, vale o modo pedido e, no padrão, o que o perfil define.
    assert_eq!(ProfileDefault.resolve(ScreenMode::Fullscreen, false), Fullscreen);
    assert_eq!(ProfileDefault.resolve(ScreenMode::Custom, false), Tab);
    assert_eq!(ProfileDefault.resolve(ScreenMode::Windowed, false), Tab);
    assert_eq!(Tab.resolve(ScreenMode::Fullscreen, false), Tab);
    assert_eq!(Fullscreen.resolve(ScreenMode::Windowed, false), Fullscreen);
    assert_eq!(Detached.resolve(ScreenMode::Fullscreen, false), Detached);
}

#[test]
fn always_dock_setting_defaults_off_and_round_trips() {
    assert!(!AppSettings::default().always_dock_connections);
    let legacy: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(!legacy.always_dock_connections);

    let on = AppSettings { always_dock_connections: true, ..AppSettings::default() };
    let json = serde_json::to_string(&on).unwrap();
    assert!(serde_json::from_str::<AppSettings>(&json).unwrap().always_dock_connections);
}

#[test]
fn window_sizes_are_remembered_per_connection() {
    use windows_rdp_manager::models::{WindowKey, WindowSize};

    let dir = TempDir::new().unwrap();
    let open = || StorageService::with_dir(dir.path().to_path_buf());
    let conn = |id: &str| WindowKey::Connection(id.to_string());
    let main = WindowSize { maximized: true, ..WindowSize::new(1300, 850) };

    let storage = open();
    assert_eq!(storage.window_size(&WindowKey::Main), None);
    // Só a primeira mudança pendente pede gravação; as seguintes vão no mesmo flush.
    assert!(storage.remember_window_size(&WindowKey::Main, main));
    assert!(!storage.remember_window_size(&conn("a"), WindowSize::new(800, 600)));
    assert!(!storage.remember_window_size(&conn("b"), WindowSize::new(1000, 700)));
    storage.flush_window_sizes().unwrap();
    assert!(!storage.remember_window_size(&conn("a"), WindowSize::new(800, 600)));

    let storage = open();
    assert_eq!(storage.window_size(&WindowKey::Main), Some(main));
    assert_eq!(storage.window_size(&conn("a")), Some(WindowSize::new(800, 600)));
    storage.forget_connection_window_size("a").unwrap();

    let storage = open();
    assert_eq!(storage.window_size(&conn("a")), None);
    assert_eq!(storage.window_size(&conn("b")), Some(WindowSize::new(1000, 700)));

    std::fs::write(dir.path().join("window_state.json"), "{corrompido").unwrap();
    assert_eq!(open().window_size(&WindowKey::Main), None);
}

#[test]
fn remembered_window_size_fits_the_current_monitor() {
    use windows_rdp_manager::models::WindowSize;

    let min = WindowSize::new(640, 420);
    let fit = |w, h, area| WindowSize::new(w, h).fit(min, area);
    assert_eq!(fit(2500, 1300, Some((1920, 1040))), WindowSize::new(1920, 1040));
    assert_eq!(fit(1000, 700, Some((1920, 1040))), WindowSize::new(1000, 700));
    assert_eq!(fit(10, 10, None), min);
    assert_eq!(fit(1000, 700, Some((600, 400))), min);
}

#[test]
fn first_run_of_a_version_is_reported_once() {
    let dir = TempDir::new().unwrap();
    let open = |version| StorageService::with_dir(dir.path().to_path_buf()).take_first_run_of(version);
    assert!(open("1.6.21"));
    assert!(!open("1.6.21"));
    assert!(open("1.6.22"));
    assert!(!open("1.6.22"));
}

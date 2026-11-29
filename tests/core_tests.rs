use std::net::TcpListener;
use std::process::Command;

use aes_gcm::aead::AeadInPlace;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use scrypt::{Params as ScryptParams, scrypt};
use tempfile::TempDir;
use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
use windows::core::PCWSTR;

use windows_rdp_manager::models::{
    AppSettings, DEFAULT_RDP_PORT, LaunchMode, RdpConnection, RdpDisplayConfig, RdpExperience,
    RdpGateway, RdpLocalResources, ScreenMode,
};
use windows_rdp_manager::services::credentials::CredentialManager;
use windows_rdp_manager::services::crypto;
use windows_rdp_manager::services::ping;
use windows_rdp_manager::services::rdp::RdpManager;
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
        created_at: 1_700_000_000_000,
        updated_at: 1_700_000_000_000,
        last_connected_at: None,
        display: RdpDisplayConfig {
            screen_mode: ScreenMode::Fullscreen,
            width: None,
            height: None,
            smart_sizing: true,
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
        launch_mode: None,
    }
}

#[test]
fn rdp_file_generation_and_sanitization() {
    let mut conn = sample_connection("test-123", "Servidor Teste", "192.168.1.50");
    // Injeta CR/LF malicioso para validar sanitização
    conn.username = "Admin\r\nfull address:s:evil.com".to_string();

    let content = RdpManager::build_rdp_content(&conn);
    assert!(content.contains("full address:s:192.168.1.50\r\n"));
    assert!(content.contains("screen mode id:i:2\r\n"));
    assert!(content.contains("use multimon:i:1\r\n"));
    assert!(content.contains("drivestoredirect:s:*\r\n"));
    assert!(content.contains("administrative session:i:1\r\n"));
    assert!(content.contains("gatewayhostname:s:gw.corp.local\r\n"));
    assert!(content.contains("gatewayusername:s:gwuser\r\n"));
    assert!(!content.contains("\nfull address:s:evil.com"));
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
    let rust_decoded: Dummy = crypto::import_with_password(&rust_payload, master_pass).unwrap();
    assert_eq!(rust_decoded, secret_data);

    // Senha errada deve falhar
    assert!(crypto::import_with_password::<Dummy>(&rust_payload, "Errada123").is_err());

    // Interoperabilidade real com Node.js (mesmo algoritmo de electron/services/cryptoService.ts)
    if let Ok(output) = Command::new("node")
        .arg("-e")
        .arg(
            r#"
const crypto = require('crypto');
const payload = JSON.parse(process.argv[1]);
const pass = process.argv[2];
const key = crypto.pbkdf2Sync(pass, Buffer.from(payload.salt, 'hex'), 100000, 32, 'sha256');
const dec = crypto.createDecipheriv('aes-256-gcm', key, Buffer.from(payload.iv, 'hex'));
dec.setAuthTag(Buffer.from(payload.tag, 'hex'));
const plain = dec.update(payload.data, 'hex', 'utf8') + dec.final('utf8');
const parsed = JSON.parse(plain);
if (parsed.password !== 'SuperSecretPassword!@#123') process.exit(2);

// Agora cifra no Node para o Rust descriptografar
const salt = crypto.randomBytes(16);
const iv = crypto.randomBytes(12);
const key2 = crypto.pbkdf2Sync(pass, salt, 100000, 32, 'sha256');
const cipher = crypto.createCipheriv('aes-256-gcm', key2, iv);
let enc = cipher.update(JSON.stringify({ server: 'node-01', password: 'NodePassword!99' }), 'utf8', 'hex');
enc += cipher.final('hex');
console.log(JSON.stringify({ salt: salt.toString('hex'), iv: iv.toString('hex'), tag: cipher.getAuthTag().toString('hex'), data: enc, version: '1.0' }));
"#,
        )
        .arg(&rust_payload)
        .arg(master_pass)
        .output()
    {
        assert!(
            output.status.success(),
            "Node.js falhou ao validar backup do Rust: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node_payload = String::from_utf8(output.stdout).unwrap();
        let from_node: Dummy = crypto::import_with_password(node_payload.trim(), master_pass)
            .expect("Rust deve descriptografar backup gerado pelo Node/Electron");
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

    // 4. Settings migration (launchModeVersion < 2 forces Embedded)
    let legacy_settings = r#"{"defaultLaunchMode":"direct","launchModeVersion":1}"#;
    std::fs::write(dir2.path().join("settings.json"), legacy_settings).unwrap();
    let migrated: AppSettings = storage2.get_settings();
    assert_eq!(migrated.default_launch_mode, LaunchMode::Embedded);
    assert_eq!(migrated.launch_mode_version, Some(2));

    // 5. Delete
    assert!(storage.delete_connection("srv-1").unwrap());
    assert!(storage.get_connections().is_empty());
}

#[test]
fn credential_manager_acquire_and_release_ref_counting() {
    let creds = CredentialManager::new();
    let target = "TERMSRV/rdp-manager-unit-test.invalid".to_string();
    let targets = vec![target.clone()];

    let acquired = creds
        .acquire(&targets, "CORP\\tester", "PassTest!99")
        .expect("CredWriteW deve gravar credencial temporária");
    assert_eq!(acquired, targets);

    // Segunda aquisição incrementa ref-count
    creds
        .acquire(&targets, "CORP\\tester", "PassTest!99")
        .unwrap();

    // Primeira liberação NÃO deve deletar ainda
    creds.release(&targets);
    assert!(cred_exists(&target));

    // Segunda liberação DEVE deletar
    creds.release(&targets);
    assert!(!cred_exists(&target));
}

fn cred_exists(target: &str) -> bool {
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        if CredReadW(PCWSTR(wide.as_ptr()), CRED_TYPE_GENERIC, None, &mut ptr).is_ok() {
            CredFree(ptr as *const core::ffi::c_void);
            true
        } else {
            false
        }
    }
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
}

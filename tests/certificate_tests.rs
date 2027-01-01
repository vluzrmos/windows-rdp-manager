//! Validação do certificado do servidor RDP e do RD Gateway, com um servidor TLS local que para
//! logo depois do handshake.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tempfile::TempDir;

use windows_rdp_manager::models::RdpConnection;
use windows_rdp_manager::services::audio::SessionAudioControl;
use windows_rdp_manager::services::certificate_trust::{
    CertificateTrust, UntrustedCertificate, fingerprint,
};
use windows_rdp_manager::services::ensure_tls_crypto_provider;
use windows_rdp_manager::services::ironrdp_session::{SessionEvent, spawn_session};
use windows_rdp_manager::services::storage::StorageService;

const TIMEOUT: Duration = Duration::from_secs(20);

static CA: Mutex<Option<CertifiedIssuer<'static, KeyPair>>> = Mutex::new(None);

/// Faz a validação normal confiar só na autoridade de teste, sem tocar nos certificados do Windows.
fn install_test_ca() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        ensure_tls_crypto_provider();
        let mut params = CertificateParams::new(vec![]).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        // O nome padrão é o mesmo dos certificados autoassinados, que pareceriam emitidos por ela.
        params
            .distinguished_name
            .push(DnType::CommonName, "Autoridade de teste");
        let ca = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("rdp-test-ca-{}.pem", std::process::id()));
        std::fs::write(&path, ca.pem()).unwrap();
        // SAFETY: roda uma vez, antes de qualquer teste deste arquivo abrir uma sessão.
        unsafe { std::env::set_var("SSL_CERT_FILE", &path) };
        *CA.lock().unwrap() = Some(ca);
    });
}

#[derive(Clone)]
struct Identity {
    certificate: Vec<u8>,
    key: Vec<u8>,
}

fn self_signed() -> Identity {
    let key = KeyPair::generate().unwrap();
    let params = CertificateParams::new(vec!["127.0.0.1".into(), "localhost".into()]).unwrap();
    Identity {
        certificate: params.self_signed(&key).unwrap().der().to_vec(),
        key: key.serialize_der(),
    }
}

fn signed_by_ca(names: &[&str], edit: impl FnOnce(&mut CertificateParams)) -> Identity {
    install_test_ca();
    let key = KeyPair::generate().unwrap();
    let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    let mut params = CertificateParams::new(names).unwrap();
    edit(&mut params);
    let ca = CA.lock().unwrap();
    let certificate = params.signed_by(&key, ca.as_ref().unwrap()).unwrap();
    Identity {
        certificate: certificate.der().to_vec(),
        key: key.serialize_der(),
    }
}

struct Server {
    port: u16,
    identity: Arc<Mutex<Identity>>,
    /// Se cada handshake TLS foi concluído pelo cliente.
    handshakes: Receiver<bool>,
}

impl Server {
    fn rdp(identity: Identity) -> Self {
        Self::start(identity, true)
    }

    fn gateway(identity: Identity) -> Self {
        Self::start(identity, false)
    }

    fn start(identity: Identity, negotiate: bool) -> Self {
        install_test_ca();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let identity = Arc::new(Mutex::new(identity));
        let (tx, handshakes) = mpsc::channel();
        let current = Arc::clone(&identity);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let identity = current.lock().unwrap().clone();
                if tx.send(handshake(stream.unwrap(), identity, negotiate)).is_err() {
                    return;
                }
            }
        });
        Self {
            port,
            identity,
            handshakes,
        }
    }

    fn replace_identity(&self, identity: Identity) {
        *self.identity.lock().unwrap() = identity;
    }
}

fn handshake(mut stream: TcpStream, identity: Identity, negotiate: bool) -> bool {
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    if negotiate {
        // X.224 Connection Request, respondido com um Connection Confirm que escolhe TLS.
        let mut header = [0u8; 4];
        stream.read_exact(&mut header).unwrap();
        let len = usize::from(u16::from_be_bytes([header[2], header[3]]));
        stream.read_exact(&mut vec![0u8; len - 4]).unwrap();
        stream
            .write_all(&[
                0x03, 0x00, 0x00, 0x13, // TPKT, 19 bytes
                0x0E, 0xD0, 0x00, 0x00, 0x12, 0x34, 0x00, // X.224 CC
                0x02, 0x00, 0x08, 0x00, 0x01, 0x00, 0x00, 0x00, // RDP_NEG_RSP: PROTOCOL_SSL
            ])
            .unwrap();
    }
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.certificate.into()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key)),
        )
        .unwrap();
    let mut tls = rustls::ServerConnection::new(Arc::new(config)).unwrap();
    while tls.is_handshaking() {
        if tls.complete_io(&mut stream).is_err() {
            return false;
        }
    }
    true
}

fn connection(port: u16) -> RdpConnection {
    serde_json::from_value(serde_json::json!({
        "id": "cert", "name": "Certificado", "host": "127.0.0.1", "port": port,
        "username": "tester", "resources": { "redirectClipboard": false },
    }))
    .unwrap()
}

fn trust_in(dir: &TempDir) -> CertificateTrust {
    CertificateTrust::new(Arc::new(StorageService::with_dir(dir.path().into())))
}

/// Abre uma sessão e espera ela terminar. Devolve o certificado recusado, se houve um.
fn connect(
    server: &Server,
    conn: &RdpConnection,
    trust: &CertificateTrust,
) -> Option<UntrustedCertificate> {
    let audio = SessionAudioControl::new(false);
    let (_handle, rx) = spawn_session(conn, "senha", (1280, 720), &audio, trust).unwrap();
    let deadline = Instant::now() + TIMEOUT;
    let mut refused = None;
    loop {
        match rx.try_recv() {
            Ok(SessionEvent::UntrustedCertificate(certificate)) => {
                assert!(refused.is_none(), "avisou duas vezes na mesma tentativa");
                refused = Some(*certificate);
            }
            Ok(SessionEvent::Disconnected(_)) => break,
            Ok(_) => {}
            Err(_) => {
                assert!(Instant::now() < deadline, "a sessão não terminou");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    let completed = server.handshakes.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        completed,
        refused.is_none(),
        "o handshake só pode terminar com um certificado aceito"
    );
    refused
}

#[test]
fn valid_certificate_connects_without_warning() {
    let server = Server::rdp(signed_by_ca(&["127.0.0.1"], |_| {}));
    let dir = TempDir::new().unwrap();
    assert_eq!(connect(&server, &connection(server.port), &trust_in(&dir)), None);
    assert!(!dir.path().join("trusted_certificates.json").exists());
}

#[test]
fn invalid_certificate_asks_and_remembers_the_answer() {
    let identity = self_signed();
    let server = Server::rdp(identity.clone());
    let conn = connection(server.port);
    let dir = TempDir::new().unwrap();

    let refused = connect(&server, &conn, &trust_in(&dir)).expect("deveria perguntar");
    assert_eq!(refused.endpoint, format!("127.0.0.1:{}", server.port));
    assert_eq!(refused.fingerprint, fingerprint(&identity.certificate));
    assert_eq!(refused.subject.as_deref(), Some("rcgen self signed cert"));
    assert!(refused.valid_until.is_some());
    assert!(refused.reason.contains("autoridade"), "{}", refused.reason);
    assert!(!refused.is_gateway);
    assert_eq!(refused.previous, None);

    // Sem decisão, continua perguntando. Depois, vale até para outra abertura do app.
    assert!(connect(&server, &conn, &trust_in(&dir)).is_some());
    trust_in(&dir).trust(&refused).unwrap();
    assert_eq!(connect(&server, &conn, &trust_in(&dir)), None);
}

#[test]
fn changed_certificate_warns_again() {
    let server = Server::rdp(self_signed());
    let conn = connection(server.port);
    let dir = TempDir::new().unwrap();
    let trust = trust_in(&dir);

    let first = connect(&server, &conn, &trust).unwrap();
    trust.trust(&first).unwrap();

    server.replace_identity(self_signed());
    let second = connect(&server, &conn, &trust).expect("o certificado mudou");
    assert_ne!(second.fingerprint, first.fingerprint);
    assert_eq!(second.previous.as_ref().unwrap().fingerprint, first.fingerprint);

    trust.trust(&second).unwrap();
    assert_eq!(connect(&server, &conn, &trust), None);
}

#[test]
fn accepting_once_lasts_only_for_the_session() {
    let server = Server::rdp(self_signed());
    let conn = connection(server.port);
    let dir = TempDir::new().unwrap();
    let trust = trust_in(&dir);

    let refused = connect(&server, &conn, &trust).unwrap();
    trust.accept_once(&refused);
    assert_eq!(connect(&server, &conn, &trust), None);
    assert!(connect(&server, &conn, &trust_in(&dir)).is_some());

    // Trocar o certificado também invalida o aceite temporário.
    server.replace_identity(self_signed());
    assert!(connect(&server, &conn, &trust).is_some());
}

#[test]
fn expired_and_wrong_name_certificates_are_explained() {
    let dir = TempDir::new().unwrap();
    let expired = Server::rdp(signed_by_ca(&["127.0.0.1"], |params| {
        params.not_before = rcgen::date_time_ymd(2000, 1, 1);
        params.not_after = rcgen::date_time_ymd(2001, 6, 15);
    }));
    let refused = connect(&expired, &connection(expired.port), &trust_in(&dir)).unwrap();
    assert!(refused.reason.contains("vencido"), "{}", refused.reason);
    assert!(refused.valid_until.unwrap().ends_with("/06/2001"));

    let other_name = Server::rdp(signed_by_ca(&["outro.exemplo.com"], |_| {}));
    let refused = connect(&other_name, &connection(other_name.port), &trust_in(&dir)).unwrap();
    assert!(refused.reason.contains("outro endereço"), "{}", refused.reason);
}

#[test]
fn gateway_certificate_is_validated_too() {
    let gateway = Server::gateway(self_signed());
    let dir = TempDir::new().unwrap();
    let trust = trust_in(&dir);
    let mut conn = connection(3389);
    conn.host = "servidor.interno".into();
    conn.gateway = serde_json::from_value(serde_json::json!({
        "enabled": true, "hostname": format!("LocalHost:{}", gateway.port),
    }))
    .unwrap();

    let refused = connect(&gateway, &conn, &trust).expect("deveria perguntar");
    assert!(refused.is_gateway);
    assert_eq!(refused.endpoint, format!("localhost:{}", gateway.port));

    trust.trust(&refused).unwrap();
    assert_eq!(connect(&gateway, &conn, &trust), None);
}

#[test]
fn deleting_the_last_connection_forgets_its_certificates() {
    let dir = TempDir::new().unwrap();
    let storage = StorageService::with_dir(dir.path().into());
    let mut first = connection(3389);
    first.host = "SRV.exemplo.com".into();
    first.gateway = serde_json::from_value(serde_json::json!({
        "enabled": true, "hostname": "gw.exemplo.com",
    }))
    .unwrap();
    let mut second = first.clone();
    second.id = "outra".into();
    second.gateway = None;
    storage.save_connection(first).unwrap();
    storage.save_connection(second).unwrap();
    for endpoint in ["srv.exemplo.com:3389", "gw.exemplo.com:443", "x.exemplo.com:3389"] {
        storage.trust_certificate(endpoint, "AA:BB").unwrap();
    }

    // O servidor ainda é usado pela outra conexão; o gateway, não.
    storage.delete_connection("cert").unwrap();
    assert!(storage.trusted_certificate("srv.exemplo.com:3389").is_some());
    assert!(storage.trusted_certificate("gw.exemplo.com:443").is_none());

    storage.delete_connection("outra").unwrap();
    assert!(storage.trusted_certificate("srv.exemplo.com:3389").is_none());
    assert!(storage.trusted_certificate("x.exemplo.com:3389").is_some());
}

#[test]
fn corrupted_trust_file_makes_the_app_ask_again() {
    let dir = TempDir::new().unwrap();
    let storage = StorageService::with_dir(dir.path().into());
    storage.trust_certificate("srv:3389", "AA:BB").unwrap();
    assert!(storage.trusted_certificate("srv:3389").is_some());
    std::fs::write(dir.path().join("trusted_certificates.json"), "{quebrado").unwrap();
    assert!(storage.trusted_certificate("srv:3389").is_none());
}

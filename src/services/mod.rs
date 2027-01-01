pub mod audio;
pub mod capture;
pub mod certificate_trust;
pub mod crypto;
pub mod device_redirection;
pub mod ironrdp_session;
pub mod ping;
pub mod storage;
pub mod updater;

/// Instala o provedor de criptografia padrão do rustls para o processo.
///
/// O binário compila dois provedores (aws-lc-rs via IronRDP/sspi e ring via
/// reqwest). Nessa situação `rustls::ClientConfig::builder()` entra em pânico
/// se nenhum provedor padrão tiver sido instalado — o que derrubava a thread
/// da sessão RDP no handshake TLS. Idempotente: chamadas repetidas são no-op.
pub fn ensure_tls_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

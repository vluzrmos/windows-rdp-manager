//! Confiança em certificados de servidores RDP e RD Gateway que o Windows não reconhece.
//!
//! Servidores RDP costumam usar certificado autoassinado. Em vez de aceitar qualquer um, o app
//! guarda a impressão digital que o usuário aprovou para cada servidor e avisa quando ela muda.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use chrono::{DateTime, Local};
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertCreateCertificateContext,
    CertFreeCertificateContext, CertGetNameStringW, X509_ASN_ENCODING,
};

use crate::models::{RdpConnection, TrustedCertificate};
use crate::services::storage::StorageService;

const DEFAULT_GATEWAY_PORT: u16 = 443;

/// Certificado recusado, com o que o usuário precisa para decidir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UntrustedCertificate {
    /// `host:porta`, a chave com que a confiança é guardada.
    pub endpoint: String,
    pub is_gateway: bool,
    pub fingerprint: String,
    pub reason: &'static str,
    /// Nome para o qual o certificado diz ter sido emitido.
    pub subject: Option<String>,
    /// Último dia de validade.
    pub valid_until: Option<String>,
    /// Certificado em que o usuário confiava neste servidor, se era outro.
    pub previous: Option<TrustedCertificate>,
}

/// Decisões do usuário: as lembradas ficam no disco; as demais, só nesta sessão.
#[derive(Clone)]
pub struct CertificateTrust {
    storage: Arc<StorageService>,
    accepted_once: Arc<Mutex<HashMap<String, String>>>,
}

impl CertificateTrust {
    pub fn new(storage: Arc<StorageService>) -> Self {
        Self {
            storage,
            accepted_once: Arc::default(),
        }
    }

    pub fn trust(&self, certificate: &UntrustedCertificate) -> Result<()> {
        self.storage
            .trust_certificate(&certificate.endpoint, &certificate.fingerprint)
    }

    /// Aceita o certificado até a sessão ser fechada, inclusive nas reconexões.
    pub fn accept_once(&self, certificate: &UntrustedCertificate) {
        self.accepted_once.lock().unwrap().insert(
            certificate.endpoint.clone(),
            certificate.fingerprint.clone(),
        );
    }

    /// `None` se o usuário já confia neste certificado para este servidor.
    /// Só deve ser chamado para certificados que a validação normal recusou.
    pub fn check(
        &self,
        conn: &RdpConnection,
        certificate: &[u8],
        endpoint: &str,
        error: &str,
    ) -> Option<UntrustedCertificate> {
        let is_gateway = gateway_host(conn).is_some_and(|gw| gw.eq_ignore_ascii_case(endpoint));
        let endpoint = if is_gateway {
            gateway_endpoint(endpoint)
        } else {
            endpoint.to_ascii_lowercase()
        };
        let fingerprint = fingerprint(certificate);

        if self.accepted_once.lock().unwrap().get(&endpoint) == Some(&fingerprint) {
            return None;
        }
        let previous = self.storage.trusted_certificate(&endpoint);
        if previous
            .as_ref()
            .is_some_and(|p| p.fingerprint == fingerprint)
        {
            return None;
        }

        let (subject, valid_until) = describe(certificate);
        Some(UntrustedCertificate {
            endpoint,
            is_gateway,
            fingerprint,
            reason: reason(error),
            subject,
            valid_until,
            previous,
        })
    }
}

/// Servidores cujos certificados pertencem à conexão, com as mesmas chaves de
/// [`CertificateTrust::check`].
pub fn connection_endpoints(conn: &RdpConnection) -> Vec<String> {
    let host = conn.host.trim();
    let port = conn.effective_port();
    let server = ironrdp_client::config::Destination::from_parts(host, port);
    std::iter::once(server.to_string().to_ascii_lowercase())
        .chain(gateway_host(conn).map(gateway_endpoint))
        .collect()
}

fn gateway_host(conn: &RdpConnection) -> Option<&str> {
    conn.gateway
        .as_ref()
        .filter(|gw| gw.enabled)
        .map(|gw| gw.hostname.trim())
        .filter(|host| !host.is_empty())
}

/// Com e sem a porta padrão é o mesmo gateway.
fn gateway_endpoint(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    let has_port = host
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    if has_port {
        host
    } else {
        format!("{host}:{DEFAULT_GATEWAY_PORT}")
    }
}

/// SHA-256 no formato `AA:BB:...`, como no visualizador de certificados.
pub fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Traduz o erro do rustls, que o IronRDP só entrega como texto.
fn reason(error: &str) -> &'static str {
    let error = error.to_ascii_lowercase();
    let has = |text: &str| error.contains(text);
    if has("unknownissuer") || has("causedasendentity") {
        "O certificado não foi emitido por uma autoridade confiável."
    } else if has("not valid for name") || has("notvalidforname") {
        "O certificado foi emitido para outro endereço."
    } else if has("not valid yet") || has("notvalidyet") {
        "O certificado ainda não é válido."
    } else if has("expired") {
        "O certificado está vencido."
    } else {
        "O Windows não conseguiu validar o certificado."
    }
}

struct CertificateContext(*mut CERT_CONTEXT);

impl Drop for CertificateContext {
    fn drop(&mut self) {
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.0));
        }
    }
}

/// Nome e último dia de validade. São só informativos: quem decide é a impressão digital.
fn describe(certificate: &[u8]) -> (Option<String>, Option<String>) {
    let context = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, certificate) };
    if context.is_null() {
        return (None, None);
    }
    let context = CertificateContext(context);

    let mut name = [0u16; 256];
    let len = unsafe {
        CertGetNameStringW(
            context.0,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(&mut name),
        )
    };
    // O tamanho inclui o terminador. O texto vem do servidor: nada de quebras de linha na tela.
    let subject: String = String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)])
        .chars()
        .filter(|c| !c.is_control())
        .collect();

    let not_after = unsafe { (*(*context.0).pCertInfo).NotAfter };
    (
        Some(subject).filter(|s| !s.is_empty()),
        local_date(not_after),
    )
}

fn local_date(time: FILETIME) -> Option<String> {
    const TICKS_PER_SECOND: i64 = 10_000_000;
    const SECONDS_FROM_1601_TO_1970: i64 = 11_644_473_600;
    let ticks = (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime);
    format_date(ticks / TICKS_PER_SECOND - SECONDS_FROM_1601_TO_1970)
}

fn format_date(unix_seconds: i64) -> Option<String> {
    DateTime::from_timestamp(unix_seconds, 0)
        .map(|date| date.with_timezone(&Local).format("%d/%m/%Y").to_string())
}

/// Dia em que o usuário passou a confiar no certificado.
pub fn trusted_since(certificate: &TrustedCertificate) -> Option<String> {
    format_date(i64::try_from(certificate.trusted_at / 1000).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_endpoint_normalizes_case_and_default_port() {
        assert_eq!(gateway_endpoint("GW.exemplo.com"), "gw.exemplo.com:443");
        assert_eq!(gateway_endpoint("gw.exemplo.com:443"), "gw.exemplo.com:443");
        assert_eq!(gateway_endpoint("gw.exemplo.com:8443"), "gw.exemplo.com:8443");
    }

    #[test]
    fn reason_translates_rustls_errors() {
        for (error, expected) in [
            ("invalid peer certificate: UnknownIssuer", "autoridade"),
            (
                "invalid peer certificate: Other(OtherError(CaUsedAsEndEntity))",
                "autoridade",
            ),
            (
                "invalid peer certificate: certificate not valid for name \"a\"",
                "outro endereço",
            ),
            ("invalid peer certificate: certificate expired: ...", "vencido"),
            (
                "invalid peer certificate: certificate not valid yet: ...",
                "ainda não",
            ),
            ("invalid peer certificate: BadSignature", "não conseguiu"),
        ] {
            assert!(reason(error).contains(expected), "{error}");
        }
    }

    #[test]
    fn describe_ignores_garbage() {
        assert_eq!(describe(b"isto nao e um certificado"), (None, None));
    }
}

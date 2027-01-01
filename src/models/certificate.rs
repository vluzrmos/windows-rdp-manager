use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Certificado que o usuário decidiu aceitar em um servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedCertificate {
    /// SHA-256 do certificado, no formato `AA:BB:...`.
    pub fingerprint: String,
    /// Unix (milissegundos) em que passou a ser confiável.
    pub trusted_at: u64,
}

/// Certificados confiáveis por servidor (`host:porta`), do arquivo `trusted_certificates.json`.
pub type TrustedCertificates = BTreeMap<String, TrustedCertificate>;

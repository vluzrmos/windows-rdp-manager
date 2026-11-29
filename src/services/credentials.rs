use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredWriteW,
};
use windows::core::PWSTR;
use zeroize::Zeroizing;

use crate::models::{DEFAULT_RDP_PORT, RdpConnection};

/// Gerencia credenciais temporárias `TERMSRV/*` no Windows Credential Manager
/// usando contagem de referências por alvo (remove apenas quando a última sessão fecha).
#[derive(Default)]
pub struct CredentialManager {
    refs: Mutex<HashMap<String, usize>>,
}

impl CredentialManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn targets_for(conn: &RdpConnection) -> Vec<String> {
        let mut targets = vec![format!("TERMSRV/{}", conn.host)];
        let port = conn.effective_port();
        if port != DEFAULT_RDP_PORT {
            targets.push(format!("TERMSRV/{}:{}", conn.host, port));
        }
        targets
    }

    pub fn acquire(&self, targets: &[String], username: &str, password: &str) -> Result<Vec<String>> {
        if username.is_empty() || password.is_empty() || targets.is_empty() {
            return Ok(Vec::new());
        }

        // UTF-16LE sem terminador nulo (padrão do CredentialBlob do Windows)
        let utf16_units: Zeroizing<Vec<u16>> = Zeroizing::new(password.encode_utf16().collect());
        let mut blob_bytes: Zeroizing<Vec<u8>> = Zeroizing::new(Vec::with_capacity(utf16_units.len() * 2));
        for unit in utf16_units.iter() {
            blob_bytes.extend_from_slice(&unit.to_le_bytes());
        }

        let mut user_wide: Vec<u16> = username.encode_utf16().chain(std::iter::once(0)).collect();
        let mut acquired = Vec::with_capacity(targets.len());

        for target in targets {
            let mut target_wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
            let cred = CREDENTIALW {
                Flags: CRED_FLAGS(0),
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target_wide.as_mut_ptr()),
                Comment: PWSTR::null(),
                LastWritten: Default::default(),
                CredentialBlobSize: u32::try_from(blob_bytes.len())
                    .map_err(|_| anyhow!("Senha excede o limite do Credential Manager"))?,
                CredentialBlob: blob_bytes.as_mut_ptr(),
                Persist: CRED_PERSIST_SESSION,
                AttributeCount: 0,
                Attributes: std::ptr::null_mut(),
                TargetAlias: PWSTR::null(),
                UserName: PWSTR(user_wide.as_mut_ptr()),
            };

            let ok = unsafe { CredWriteW(&cred, 0) };
            if ok.is_err() {
                let err = unsafe { GetLastError() };
                // Reverte eventuais credenciais recém gravadas se uma falhar
                if !acquired.is_empty() {
                    self.release(&acquired);
                }
                return Err(anyhow!(
                    "CredWriteW falhou para {} (erro Win32 {:?})",
                    target,
                    err
                ));
            }
            acquired.push(target.clone());
        }

        let mut refs = self.refs.lock().unwrap();
        for target in &acquired {
            *refs.entry(target.clone()).or_insert(0) += 1;
        }
        Ok(acquired)
    }

    pub fn release(&self, targets: &[String]) {
        let to_delete: Vec<String> = {
            let mut refs = self.refs.lock().unwrap();
            targets
                .iter()
                .filter_map(|target| {
                    let count = refs.get(target).copied().unwrap_or(1);
                    if count <= 1 {
                        refs.remove(target);
                        Some(target.clone())
                    } else {
                        refs.insert(target.clone(), count - 1);
                        None
                    }
                })
                .collect()
        };

        for target in to_delete {
            let target_wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                let _ = CredDeleteW(
                    windows::core::PCWSTR(target_wide.as_ptr()),
                    CRED_TYPE_GENERIC,
                    None,
                );
            }
        }
    }
}

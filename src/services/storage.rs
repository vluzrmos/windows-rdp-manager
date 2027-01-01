use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::models::{
    AppSettings, ExportData, RdpConnection, TrustedCertificate, TrustedCertificates,
    UpdateCheckState, WindowKey, WindowSize, WindowSizes,
};
use crate::platform::app_identity::DATA_DIR_NAME;
use crate::services::{certificate_trust, crypto};

pub struct StorageService {
    data_dir: PathBuf,
    io_lock: Mutex<()>,
    window_sizes: Mutex<WindowSizesCache>,
}

/// Tamanhos de janela em memória; o disco só é atualizado em `flush_window_sizes`.
#[derive(Default)]
struct WindowSizesCache {
    /// `None` até a primeira leitura do arquivo.
    sizes: Option<WindowSizes>,
    dirty: bool,
}

impl StorageService {
    pub fn default_user_data() -> Self {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(DATA_DIR_NAME);
        Self::with_dir(base)
    }

    pub fn with_dir(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            io_lock: Mutex::new(()),
            window_sizes: Mutex::default(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn ensure_dir(&self) -> Result<()> {
        if !self.data_dir.exists() {
            fs::create_dir_all(&self.data_dir)?;
        }
        Ok(())
    }

    fn connections_file(&self) -> PathBuf {
        self.data_dir.join("connections.json")
    }

    fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    fn update_state_file(&self) -> PathBuf {
        self.data_dir.join("update_state.json")
    }

    fn window_state_file(&self) -> PathBuf {
        self.data_dir.join("window_state.json")
    }

    fn trusted_certificates_file(&self) -> PathBuf {
        self.data_dir.join("trusted_certificates.json")
    }

    fn last_version_file(&self) -> PathBuf {
        self.data_dir.join("last_version.txt")
    }

    /// `true` só na primeira vez que o app abre em `version`.
    pub fn take_first_run_of(&self, version: &str) -> bool {
        let _guard = self.io_lock.lock().unwrap();
        let file = self.last_version_file();
        if fs::read_to_string(&file).is_ok_and(|last| last.trim() == version) {
            return false;
        }
        // Sem conseguir gravar, não repete o aviso a cada abertura.
        self.write_atomic(&file, version).is_ok()
    }

    fn write_atomic(&self, path: &Path, content: &str) -> Result<()> {
        self.ensure_dir()?;
        let tmp_name = format!(
            "{}.{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data"),
            Uuid::new_v4()
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, content.as_bytes())
            .with_context(|| format!("Erro ao gravar arquivo temporário {}", tmp_path.display()))?;
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err).with_context(|| format!("Erro ao atualizar {}", path.display()));
        }
        Ok(())
    }

    fn read_raw_connections(&self) -> Vec<RdpConnection> {
        let file = self.connections_file();
        if !file.exists() {
            return Vec::new();
        }
        match fs::read_to_string(&file) {
            Ok(data) => serde_json::from_str::<Vec<RdpConnection>>(&data).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    fn write_raw_connections(&self, connections: &[RdpConnection]) -> Result<()> {
        let json = serde_json::to_string_pretty(connections)?;
        self.write_atomic(&self.connections_file(), &json)
    }

    /// Retorna todas as conexões cadastradas sem senha em texto plano (apenas `has_password`).
    pub fn get_connections(&self) -> Vec<RdpConnection> {
        let _guard = self.io_lock.lock().unwrap();
        self.read_raw_connections()
            .into_iter()
            .map(|mut c| {
                c.has_password = Some(
                    c.encrypted_password
                        .as_deref()
                        .is_some_and(|s| !s.is_empty()),
                );
                c.password = None;
                c
            })
            .collect()
    }

    /// Salva ou atualiza uma conexão criptografando eventual senha informada em texto plano via DPAPI.
    pub fn save_connection(&self, mut connection: RdpConnection) -> Result<RdpConnection> {
        let _guard = self.io_lock.lock().unwrap();
        let mut connections = self.read_raw_connections();

        let now = now_ms();
        if connection.id.trim().is_empty() {
            connection.id = Uuid::new_v4().to_string();
        }

        let existing_idx = connections.iter().position(|c| c.id == connection.id);
        let existing_enc = existing_idx.and_then(|i| connections[i].encrypted_password.clone());

        let encrypted_password = match connection.password.take() {
            Some(plain) if !plain.is_empty() => Some(crypto::encrypt_dpapi(&plain)?),
            Some(_) => None, // explicitamente limpa
            None => connection.encrypted_password.take().or(existing_enc),
        };

        connection.encrypted_password = encrypted_password;
        connection.has_password = Some(
            connection
                .encrypted_password
                .as_deref()
                .is_some_and(|s| !s.is_empty()),
        );
        connection.updated_at = now;
        if connection.created_at == 0 {
            connection.created_at = existing_idx
                .map(|i| connections[i].created_at)
                .filter(|&ts| ts > 0)
                .unwrap_or(now);
        }

        if let Some(idx) = existing_idx {
            connections[idx] = connection.clone();
        } else {
            connections.push(connection.clone());
        }

        self.write_raw_connections(&connections)?;
        Ok(connection)
    }

    pub fn delete_connection(&self, id: &str) -> Result<bool> {
        let _guard = self.io_lock.lock().unwrap();
        let mut connections = self.read_raw_connections();
        let Some(idx) = connections.iter().position(|c| c.id == id) else {
            return Ok(false);
        };
        let removed = connections.remove(idx);
        self.write_raw_connections(&connections)?;
        // A conexão já foi excluída: falhar aqui só deixa uma impressão digital sem uso.
        let _ = self.forget_unused_certificates(&removed, &connections);
        Ok(true)
    }

    /// Esquece os certificados dos servidores que só a conexão removida usava.
    fn forget_unused_certificates(
        &self,
        removed: &RdpConnection,
        remaining: &[RdpConnection],
    ) -> Result<()> {
        let mut certificates = self.read_trusted_certificates();
        let initial_len = certificates.len();
        for endpoint in certificate_trust::connection_endpoints(removed) {
            let in_use = remaining
                .iter()
                .any(|c| certificate_trust::connection_endpoints(c).contains(&endpoint));
            if !in_use {
                certificates.remove(&endpoint);
            }
        }
        if certificates.len() == initial_len {
            return Ok(());
        }
        self.write_trusted_certificates(&certificates)
    }

    /// Arquivo ausente ou inválido vira lista vazia: o app volta a perguntar.
    fn read_trusted_certificates(&self) -> TrustedCertificates {
        fs::read_to_string(self.trusted_certificates_file())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    fn write_trusted_certificates(&self, certificates: &TrustedCertificates) -> Result<()> {
        let json = serde_json::to_string_pretty(certificates)?;
        self.write_atomic(&self.trusted_certificates_file(), &json)
    }

    pub fn trusted_certificate(&self, endpoint: &str) -> Option<TrustedCertificate> {
        let _guard = self.io_lock.lock().unwrap();
        self.read_trusted_certificates().remove(endpoint)
    }

    /// Passa a confiar no certificado, no lugar do que estava guardado para o servidor.
    pub fn trust_certificate(&self, endpoint: &str, fingerprint: &str) -> Result<()> {
        let _guard = self.io_lock.lock().unwrap();
        let mut certificates = self.read_trusted_certificates();
        certificates.insert(
            endpoint.to_string(),
            TrustedCertificate {
                fingerprint: fingerprint.to_string(),
                trusted_at: now_ms(),
            },
        );
        self.write_trusted_certificates(&certificates)
    }

    /// Descriptografa a senha de uma conexão específica (para revelar ou conectar).
    /// Migra automaticamente senhas no formato antigo `fallback:` para DPAPI.
    pub fn get_decrypted_password(&self, id: &str) -> Result<Zeroizing<String>> {
        let _guard = self.io_lock.lock().unwrap();
        let mut connections = self.read_raw_connections();
        let Some(conn) = connections.iter_mut().find(|c| c.id == id) else {
            return Ok(Zeroizing::new(String::new()));
        };
        let Some(enc) = conn.encrypted_password.as_deref() else {
            return Ok(Zeroizing::new(String::new()));
        };
        if enc.is_empty() {
            return Ok(Zeroizing::new(String::new()));
        }

        let password = crypto::decrypt_dpapi(enc)?;
        if !password.is_empty()
            && enc.starts_with("fallback:")
            && let Ok(re_encrypted) = crypto::encrypt_dpapi(&password)
        {
            conn.encrypted_password = Some(re_encrypted);
            let _ = self.write_raw_connections(&connections);
        }
        Ok(password)
    }

    pub fn update_last_connected(&self, id: &str) -> Result<()> {
        let _guard = self.io_lock.lock().unwrap();
        let mut connections = self.read_raw_connections();
        if let Some(conn) = connections.iter_mut().find(|c| c.id == id) {
            conn.last_connected_at = Some(now_ms());
            self.write_raw_connections(&connections)?;
        }
        Ok(())
    }

    pub fn export_connections(&self, master_password: &str) -> Result<String> {
        let _guard = self.io_lock.lock().unwrap();
        let connections = self.read_raw_connections();

        let mut plain_connections = Vec::with_capacity(connections.len());
        for mut c in connections {
            let plain = match c.encrypted_password.as_deref() {
                Some(enc) if !enc.is_empty() => {
                    let dec = crypto::decrypt_dpapi(enc)
                        .unwrap_or_else(|_| Zeroizing::new(String::new()));
                    if dec.is_empty() {
                        None
                    } else {
                        Some((*dec).clone())
                    }
                }
                _ => None,
            };
            c.password = plain;
            c.encrypted_password = None;
            plain_connections.push(c);
        }

        let payload = ExportData {
            version: "1.0.0".to_string(),
            exported_at: now_ms(),
            connections: plain_connections,
        };

        crypto::export_with_password(&payload, master_password)
    }

    pub fn import_connections(&self, payload: &str, master_password: &str) -> Result<usize> {
        let data: ExportData = crypto::import_with_password(payload, master_password)?;
        let _guard = self.io_lock.lock().unwrap();
        let mut current = self.read_raw_connections();
        let mut imported_count = 0usize;
        let now = now_ms();

        for mut item in data.connections {
            if item.host.trim().is_empty() || has_control_chars(&item.host) {
                continue;
            }
            if !is_safe_id(&item.id) {
                item.id = Uuid::new_v4().to_string();
            }

            let encrypted_password = match item.password.take() {
                Some(plain) if !plain.is_empty() => Some(crypto::encrypt_dpapi(&plain)?),
                _ => None,
            };

            item.encrypted_password = encrypted_password;
            item.has_password = Some(
                item.encrypted_password
                    .as_deref()
                    .is_some_and(|s| !s.is_empty()),
            );
            item.updated_at = now;
            if item.created_at == 0 {
                item.created_at = now;
            }

            if let Some(idx) = current.iter().position(|c| c.id == item.id) {
                current[idx] = item;
            } else {
                current.push(item);
            }
            imported_count += 1;
        }

        self.write_raw_connections(&current)?;
        Ok(imported_count)
    }

    pub fn get_settings(&self) -> AppSettings {
        let _guard = self.io_lock.lock().unwrap();
        let file = self.settings_file();
        if !file.exists() {
            return AppSettings::default();
        }
        let Ok(raw) = fs::read_to_string(&file) else {
            return AppSettings::default();
        };
        let Ok(saved) = serde_json::from_str::<AppSettings>(&raw) else {
            return AppSettings::default();
        };
        saved
    }

    pub fn save_settings(&self, settings: AppSettings) -> Result<AppSettings> {
        let _guard = self.io_lock.lock().unwrap();
        let json = serde_json::to_string_pretty(&settings)?;
        self.write_atomic(&self.settings_file(), &json)?;
        Ok(settings)
    }

    /// Lê o estado da verificação de atualizações; arquivo ausente ou inválido vira o padrão.
    pub fn get_update_check_state(&self) -> UpdateCheckState {
        let _guard = self.io_lock.lock().unwrap();
        fs::read_to_string(self.update_state_file())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_update_check_state(&self, state: &UpdateCheckState) -> Result<()> {
        let _guard = self.io_lock.lock().unwrap();
        let json = serde_json::to_string_pretty(state)?;
        self.write_atomic(&self.update_state_file(), &json)
    }

    /// Acessa os tamanhos em memória; arquivo ausente ou inválido vira o padrão.
    fn with_window_sizes<R>(&self, f: impl FnOnce(&mut WindowSizes, &mut bool) -> R) -> R {
        let mut cache = self.window_sizes.lock().unwrap();
        let WindowSizesCache { sizes, dirty } = &mut *cache;
        let sizes = sizes.get_or_insert_with(|| {
            fs::read_to_string(self.window_state_file())
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default()
        });
        f(sizes, dirty)
    }

    pub fn window_size(&self, key: &WindowKey) -> Option<WindowSize> {
        self.with_window_sizes(|sizes, _| match key {
            WindowKey::Main => sizes.main,
            WindowKey::Connection(id) => sizes.connections.get(id).copied(),
        })
    }

    /// Guarda o tamanho em memória. Retorna `true` se passou a haver algo a gravar, isto é,
    /// se quem chamou deve agendar um `flush_window_sizes`.
    pub fn remember_window_size(&self, key: &WindowKey, size: WindowSize) -> bool {
        self.with_window_sizes(|sizes, dirty| {
            let previous = match key {
                WindowKey::Main => sizes.main.replace(size),
                WindowKey::Connection(id) => sizes.connections.insert(id.clone(), size),
            };
            let newly_dirty = previous != Some(size) && !*dirty;
            *dirty |= newly_dirty;
            newly_dirty
        })
    }

    pub fn forget_connection_window_size(&self, id: &str) -> Result<()> {
        self.with_window_sizes(|sizes, dirty| {
            *dirty |= sizes.connections.remove(id).is_some();
        });
        self.flush_window_sizes()
    }

    /// Grava os tamanhos pendentes, se houver.
    pub fn flush_window_sizes(&self) -> Result<()> {
        self.with_window_sizes(|sizes, dirty| {
            if !std::mem::take(dirty) {
                return Ok(());
            }
            let json = serde_json::to_string_pretty(sizes)?;
            self.write_atomic(&self.window_state_file(), &json)
        })
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn has_control_chars(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[allow(dead_code)]
fn _ensure_not_empty_err() -> anyhow::Error {
    anyhow!("Erro de armazenamento")
}

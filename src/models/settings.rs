use serde::{Deserialize, Serialize};

/// Dispositivo de áudio escolhido pelo usuário. O nome serve para exibi-lo quando está desconectado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemePreference {
    Light,
    Dark,
    /// Acompanha o Windows.
    #[default]
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemePreference,
    #[serde(default)]
    pub auto_check_ping: bool,
    #[serde(default = "default_ping_interval")]
    pub ping_interval_minutes: u32,
    #[serde(default)]
    pub disable_ping_status: bool,
    #[serde(default)]
    pub minimize_to_tray_on_connect: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub confirm_before_delete: bool,
    /// Abre toda nova conexão em aba, ignorando o modo de exibição do perfil.
    #[serde(default)]
    pub always_dock_connections: bool,
    /// Saída de som das sessões; `None` acompanha o dispositivo padrão do Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_output_device: Option<AudioDevice>,
    /// Microfone das sessões; `None` acompanha o dispositivo padrão do Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_input_device: Option<AudioDevice>,
    #[serde(default = "default_group")]
    pub default_group: String,
    #[serde(default)]
    pub capture_dir: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_true")]
    pub auto_update_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_update_in_background: bool,
    #[serde(default)]
    pub master_password_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_verifier_hash: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::default(),
            auto_check_ping: false,
            ping_interval_minutes: 5,
            disable_ping_status: false,
            minimize_to_tray_on_connect: false,
            minimize_to_tray: true,
            close_to_tray: true,
            start_with_windows: false,
            confirm_before_delete: true,
            always_dock_connections: false,
            audio_output_device: None,
            audio_input_device: None,
            default_group: "Geral".to_string(),
            capture_dir: String::new(),
            auto_check_updates: true,
            auto_update_enabled: true,
            auto_update_in_background: true,
            master_password_enabled: false,
            salt: None,
            password_verifier_hash: None,
        }
    }
}

fn default_ping_interval() -> u32 {
    5
}
fn default_true() -> bool {
    true
}
fn default_group() -> String {
    "Geral".to_string()
}

/// Estado persistido da verificação de atualizações (arquivo `update_state.json`).
///
/// Fica separado de `settings.json` para não ser sobrescrito quando o usuário salva as
/// configurações enquanto uma verificação roda em segundo plano.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckState {
    /// Unix (segundos) da última tentativa de verificação.
    #[serde(default)]
    pub last_update_check: u64,
    /// ETag da última resposta `200` de `api.github.com/.../releases/latest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update_etag: Option<String>,
    /// Unix (segundos) até quando não se deve consultar a API nem checar automaticamente.
    #[serde(default)]
    pub update_backoff_until: u64,
    /// Release em cache associado a `last_update_etag` (usado quando a API responde `304`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_release: Option<CachedRelease>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRelease {
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<CachedAsset>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

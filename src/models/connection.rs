use serde::{Deserialize, Serialize};

pub const DEFAULT_RDP_PORT: u16 = 3389;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScreenMode {
    #[default]
    Fullscreen,
    Custom,
    Windowed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    #[default]
    Embedded,
    Direct,
    RdpFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionLaunchMode {
    #[default]
    Default,
    Embedded,
    Direct,
    RdpFile,
}

impl ConnectionLaunchMode {
    pub fn resolve(self, global_default: LaunchMode) -> LaunchMode {
        match self {
            Self::Default => global_default,
            Self::Embedded => LaunchMode::Embedded,
            Self::Direct => LaunchMode::Direct,
            Self::RdpFile => LaunchMode::RdpFile,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpDisplayConfig {
    #[serde(default)]
    pub screen_mode: ScreenMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default = "default_true")]
    pub smart_sizing: bool,
    #[serde(default)]
    pub use_multimon: bool,
    #[serde(default = "default_color_depth")]
    pub color_depth: Option<u8>,
}

impl Default for RdpDisplayConfig {
    fn default() -> Self {
        Self {
            screen_mode: ScreenMode::Fullscreen,
            width: None,
            height: None,
            smart_sizing: true,
            use_multimon: false,
            color_depth: Some(32),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpLocalResources {
    #[serde(default = "default_true")]
    pub redirect_clipboard: bool,
    #[serde(default)]
    pub redirect_printers: bool,
    #[serde(default)]
    pub redirect_drives: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drives_to_redirect: Option<Vec<String>>,
    #[serde(default)]
    pub audio_mode: u8,
    #[serde(default)]
    pub audio_capture: bool,
}

impl Default for RdpLocalResources {
    fn default() -> Self {
        Self {
            redirect_clipboard: true,
            redirect_printers: false,
            redirect_drives: false,
            drives_to_redirect: None,
            audio_mode: 0,
            audio_capture: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpExperience {
    #[serde(default = "default_connection_type")]
    pub connection_type: u8,
    #[serde(default = "default_true")]
    pub enable_wallpaper: bool,
    #[serde(default = "default_true")]
    pub enable_font_smoothing: bool,
    #[serde(default = "default_true")]
    pub enable_desktop_composition: bool,
    #[serde(default = "default_true")]
    pub enable_theme: bool,
    #[serde(default)]
    pub admin_console: bool,
}

impl Default for RdpExperience {
    fn default() -> Self {
        Self {
            connection_type: 7,
            enable_wallpaper: true,
            enable_font_smoothing: true,
            enable_desktop_composition: true,
            enable_theme: true,
            admin_console: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpGateway {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub hostname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default = "default_gateway_usage")]
    pub usage_method: u8,
}

impl Default for RdpGateway {
    fn default() -> Self {
        Self {
            enabled: false,
            hostname: String::new(),
            username: None,
            usage_method: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpConnection {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_group")]
    pub group: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_rdp_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_password: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<u64>,

    #[serde(default)]
    pub display: RdpDisplayConfig,
    #[serde(default)]
    pub resources: RdpLocalResources,
    #[serde(default)]
    pub experience: RdpExperience,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway: Option<RdpGateway>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_mode: Option<ConnectionLaunchMode>,
}

impl RdpConnection {
    pub fn effective_port(&self) -> u16 {
        if self.port == 0 {
            DEFAULT_RDP_PORT
        } else {
            self.port
        }
    }

    pub fn effective_group(&self) -> &str {
        if self.group.trim().is_empty() {
            "Geral"
        } else {
            &self.group
        }
    }

    pub fn address_with_port(&self) -> String {
        let port = self.effective_port();
        if port != DEFAULT_RDP_PORT {
            format!("{}:{}", self.host, port)
        } else {
            self.host.clone()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportData {
    pub version: String,
    pub exported_at: u64,
    pub connections: Vec<RdpConnection>,
}

fn default_true() -> bool {
    true
}
fn default_color_depth() -> Option<u8> {
    Some(32)
}
fn default_connection_type() -> u8 {
    7
}
fn default_gateway_usage() -> u8 {
    1
}
fn default_group() -> String {
    "Geral".to_string()
}
fn default_rdp_port() -> u16 {
    DEFAULT_RDP_PORT
}

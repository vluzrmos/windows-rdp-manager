use serde::{Deserialize, Serialize};

use super::LaunchMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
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
    #[serde(default = "default_group")]
    pub default_group: String,
    #[serde(default)]
    pub default_launch_mode: LaunchMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_mode_version: Option<u32>,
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
            auto_check_ping: false,
            ping_interval_minutes: 5,
            disable_ping_status: false,
            minimize_to_tray_on_connect: false,
            minimize_to_tray: true,
            close_to_tray: true,
            start_with_windows: false,
            confirm_before_delete: true,
            default_group: "Geral".to_string(),
            default_launch_mode: LaunchMode::Embedded,
            launch_mode_version: Some(2),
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

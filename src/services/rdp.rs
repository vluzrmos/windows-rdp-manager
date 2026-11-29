use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use serde_json::json;

use crate::models::{LaunchMode, RdpConnection, ScreenMode};
use crate::services::credentials::CredentialManager;
use crate::services::window_focus;

struct EmbeddedSession {
    pid: u32,
    hwnd: Option<isize>,
}

#[derive(Debug, Deserialize)]
struct HostEvent {
    event: String,
    detail: Option<String>,
}

pub struct RdpManager {
    credentials: Arc<CredentialManager>,
    embedded_sessions: Arc<Mutex<HashMap<String, EmbeddedSession>>>,
}

impl Default for RdpManager {
    fn default() -> Self {
        Self::new(Arc::new(CredentialManager::new()))
    }
}

impl RdpManager {
    pub fn new(credentials: Arc<CredentialManager>) -> Self {
        Self {
            credentials,
            embedded_sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn host_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join("RdpHost.exe");
            if sibling.exists() {
                return sibling;
            }
            if let Some(parent) = dir.parent() {
                let parent_sibling = parent.join("RdpHost.exe");
                if parent_sibling.exists() {
                    return parent_sibling;
                }
            }
        }
        PathBuf::from("dist-native").join("RdpHost.exe")
    }

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join("rdp-manager")
    }

    /// Constrói o conteúdo padrão de um arquivo `.rdp` do Windows.
    pub fn build_rdp_content(conn: &RdpConnection) -> String {
        let mut lines: Vec<String> = Vec::new();

        lines.push(format!("full address:s:{}", conn.address_with_port()));

        if !conn.username.is_empty() {
            let full_username = match conn.domain.as_deref().filter(|d| !d.is_empty()) {
                Some(domain) => format!("{domain}\\{}", conn.username),
                None => conn.username.clone(),
            };
            lines.push(format!("username:s:{full_username}"));
        }

        let display = &conn.display;
        match display.screen_mode {
            ScreenMode::Fullscreen => lines.push("screen mode id:i:2".to_string()),
            ScreenMode::Custom | ScreenMode::Windowed => {
                lines.push("screen mode id:i:1".to_string());
                if let Some(w) = display.width {
                    lines.push(format!("desktopwidth:i:{w}"));
                }
                if let Some(h) = display.height {
                    lines.push(format!("desktopheight:i:{h}"));
                }
            }
        }

        lines.push(format!(
            "smart sizing:i:{}",
            if display.smart_sizing { 1 } else { 0 }
        ));
        lines.push(format!(
            "use multimon:i:{}",
            if display.use_multimon { 1 } else { 0 }
        ));
        lines.push(format!(
            "session bpp:i:{}",
            display.color_depth.unwrap_or(32)
        ));

        let res = &conn.resources;
        lines.push(format!(
            "redirectclipboard:i:{}",
            if res.redirect_clipboard { 1 } else { 0 }
        ));
        lines.push(format!(
            "redirectprinters:i:{}",
            if res.redirect_printers { 1 } else { 0 }
        ));
        lines.push(format!(
            "redirectdrives:i:{}",
            if res.redirect_drives { 1 } else { 0 }
        ));
        if res.redirect_drives
            && let Some(drives) = &res.drives_to_redirect
            && !drives.is_empty()
        {
            lines.push(format!("drivestoredirect:s:{}", drives.join(";")));
        }
        lines.push(format!("audiomode:i:{}", res.audio_mode));
        lines.push(format!(
            "audiocapturemode:i:{}",
            if res.audio_capture { 1 } else { 0 }
        ));

        let exp = &conn.experience;
        lines.push(format!("connection type:i:{}", exp.connection_type));
        lines.push(format!(
            "disable wallpaper:i:{}",
            if exp.enable_wallpaper { 0 } else { 1 }
        ));
        lines.push(format!(
            "allow font smoothing:i:{}",
            if exp.enable_font_smoothing { 1 } else { 0 }
        ));
        lines.push(format!(
            "allow desktop composition:i:{}",
            if exp.enable_desktop_composition { 1 } else { 0 }
        ));
        lines.push(format!(
            "disable themes:i:{}",
            if exp.enable_theme { 0 } else { 1 }
        ));
        lines.push("bitmapcachepersistenable:i:1".to_string());

        if exp.admin_console {
            lines.push("administrative session:i:1".to_string());
        }

        if let Some(gw) = &conn.gateway
            && gw.enabled
            && !gw.hostname.is_empty()
        {
            lines.push(format!("gatewayhostname:s:{}", gw.hostname));
            lines.push(format!("gatewayusagemethod:i:{}", gw.usage_method));
            lines.push("gatewayprofileusagemethod:i:1".to_string());
            lines.push("gatewaycredentialsourcetype:i:4".to_string());
            if let Some(gw_user) = gw.username.as_deref().filter(|u| !u.is_empty()) {
                lines.push(format!("gatewayusername:s:{gw_user}"));
            }
        }

        lines.push("prompt for credentials:i:0".to_string());
        lines.push("negotiate security layer:i:1".to_string());

        let sanitized: Vec<String> = lines
            .into_iter()
            .map(|line| {
                line.chars()
                    .filter(|&c| !((c as u32) < 0x20 || (c as u32) == 0x7f))
                    .collect()
            })
            .collect();
        format!("{}\r\n", sanitized.join("\r\n"))
    }

    /// Monta o payload JSON enviado via stdin ao `RdpHost.exe`.
    pub fn build_embedded_config(
        conn: &RdpConnection,
        decrypted_password: &str,
    ) -> serde_json::Value {
        let gw_enabled = conn
            .gateway
            .as_ref()
            .is_some_and(|g| g.enabled && !g.hostname.is_empty());

        json!({
            "title": conn.name,
            "host": conn.host,
            "port": conn.effective_port(),
            "username": conn.username,
            "domain": conn.domain.as_deref().unwrap_or(""),
            "password": decrypted_password,
            "screenMode": conn.display.screen_mode,
            "width": conn.display.width,
            "height": conn.display.height,
            "smartSizing": conn.display.smart_sizing,
            "colorDepth": conn.display.color_depth.unwrap_or(32),
            "redirectClipboard": conn.resources.redirect_clipboard,
            "redirectPrinters": conn.resources.redirect_printers,
            "redirectDrives": conn.resources.redirect_drives,
            "audioMode": conn.resources.audio_mode,
            "audioCapture": conn.resources.audio_capture,
            "connectionType": conn.experience.connection_type,
            "enableWallpaper": conn.experience.enable_wallpaper,
            "enableFontSmoothing": conn.experience.enable_font_smoothing,
            "enableDesktopComposition": conn.experience.enable_desktop_composition,
            "enableTheme": conn.experience.enable_theme,
            "adminConsole": conn.experience.admin_console,
            "gatewayEnabled": gw_enabled,
            "gatewayHostname": conn.gateway.as_ref().map(|g| g.hostname.as_str()).unwrap_or(""),
            "gatewayUsername": conn.gateway.as_ref().and_then(|g| g.username.as_deref()).unwrap_or(""),
            "gatewayUsageMethod": conn.gateway.as_ref().map(|g| g.usage_method).unwrap_or(1),
        })
    }

    pub fn launch_rdp(
        &self,
        conn: &RdpConnection,
        decrypted_password: &str,
        default_launch_mode: LaunchMode,
    ) -> Result<()> {
        let mut effective_mode = conn
            .launch_mode
            .unwrap_or_default()
            .resolve(default_launch_mode);

        // O cliente embutido não suporta múltiplos monitores; usa mstsc direto nesse caso
        if effective_mode == LaunchMode::Embedded && conn.display.use_multimon {
            effective_mode = LaunchMode::Direct;
        }

        if effective_mode == LaunchMode::Embedded {
            return self.launch_embedded(conn, decrypted_password);
        }

        // Registra credencial temporária no Windows Credential Manager (se houver usuário + senha)
        let credential_targets = if !conn.username.is_empty() && !decrypted_password.is_empty() {
            let full_user = match conn.domain.as_deref().filter(|d| !d.is_empty()) {
                Some(domain) => format!("{domain}\\{}", conn.username),
                None => conn.username.clone(),
            };
            let targets = CredentialManager::targets_for(conn);
            self.credentials
                .acquire(&targets, &full_user, decrypted_password)
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut args: Vec<String> = Vec::new();
        let mut temp_rdp_path: Option<PathBuf> = None;

        if effective_mode == LaunchMode::Direct {
            args.push(format!("/v:{}", conn.address_with_port()));
            match conn.display.screen_mode {
                ScreenMode::Fullscreen => args.push("/f".to_string()),
                ScreenMode::Custom => {
                    if let Some(w) = conn.display.width {
                        args.push(format!("/w:{w}"));
                    }
                    if let Some(h) = conn.display.height {
                        args.push(format!("/h:{h}"));
                    }
                }
                ScreenMode::Windowed => {}
            }
            if conn.display.use_multimon {
                args.push("/multimon".to_string());
            }
            if conn.experience.admin_console {
                args.push("/admin".to_string());
            }
        } else {
            let dir = Self::temp_dir();
            fs::create_dir_all(&dir)?;
            let safe_id = sanitize_filename(&conn.id);
            let safe_name = sanitize_filename(&conn.name);
            let rdp_path = dir.join(format!("{safe_id}_{safe_name}.rdp"));
            let rdp_content = Self::build_rdp_content(conn);
            fs::write(&rdp_path, rdp_content.as_bytes())?;
            args.push(rdp_path.to_string_lossy().into_owned());
            if conn.experience.admin_console {
                args.push("/admin".to_string());
            }
            temp_rdp_path = Some(rdp_path);
        }

        let work_dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32"));

        let mut child = Command::new("mstsc.exe")
            .args(&args)
            .current_dir(work_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Falha ao executar mstsc.exe")?;

        let credentials = Arc::clone(&self.credentials);
        std::thread::spawn(move || {
            let _ = child.wait();
            if !credential_targets.is_empty() {
                credentials.release(&credential_targets);
            }
            if let Some(path) = temp_rdp_path {
                let _ = fs::remove_file(path);
            }
        });

        Ok(())
    }

    fn launch_embedded(&self, conn: &RdpConnection, decrypted_password: &str) -> Result<()> {
        // Verifica se já existe sessão ativa para esta conexão
        let existing_hwnd = {
            let sessions = self.embedded_sessions.lock().unwrap();
            sessions.get(&conn.id).map(|s| s.hwnd)
        };

        if let Some(maybe_hwnd) = existing_hwnd {
            match maybe_hwnd {
                None => return Ok(()), // Janela ainda está iniciando
                Some(hwnd) => {
                    if window_focus::bring_to_front(hwnd) {
                        return Ok(());
                    }
                    // Janela foi fechada externamente: limpa e reabre
                    self.embedded_sessions.lock().unwrap().remove(&conn.id);
                }
            }
        }

        let host_path = Self::host_path();
        if !host_path.exists() {
            return Err(anyhow!(
                "Componente RdpHost.exe não encontrado em {}",
                host_path.display()
            ));
        }

        let payload = Self::build_embedded_config(conn, decrypted_password).to_string();
        let mut child = Command::new(&host_path)
            .arg("connect")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("Falha ao iniciar {}", host_path.display()))?;

        let pid = child.id();
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.as_bytes())
                .context("Falha ao enviar configuração para RdpHost.exe")?;
        }

        {
            let mut sessions = self.embedded_sessions.lock().unwrap();
            sessions.insert(conn.id.clone(), EmbeddedSession { pid, hwnd: None });
        }

        let sessions = Arc::clone(&self.embedded_sessions);
        let conn_id = conn.id.clone();
        let stdout = child.stdout.take();

        std::thread::spawn(move || {
            if let Some(stdout) = stdout {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(evt) = serde_json::from_str::<HostEvent>(&line)
                        && evt.event == "window"
                        && let Some(detail) = evt.detail
                        && let Ok(hwnd) = detail.trim().parse::<isize>()
                    {
                        let mut map = sessions.lock().unwrap();
                        if let Some(entry) = map.get_mut(&conn_id)
                            && entry.pid == pid
                        {
                            entry.hwnd = Some(hwnd);
                        }
                    }
                }
            }
            let _ = child.wait();
            let mut map = sessions.lock().unwrap();
            if map.get(&conn_id).is_some_and(|e| e.pid == pid) {
                map.remove(&conn_id);
            }
        });

        Ok(())
    }
}

fn sanitize_filename(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

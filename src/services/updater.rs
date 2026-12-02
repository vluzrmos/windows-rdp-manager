use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;

use crate::build_info;

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/vluzrmos/windows-rdp-manager/releases/latest";
pub const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/vluzrmos/windows-rdp-manager/releases/download/";
pub const ALLOWED_HTML_PREFIX: &str = "https://github.com/vluzrmos/windows-rdp-manager/";

const UPDATE_TEMP_DIR_NAME: &str = "windows-rdp-manager-update";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[derive(Debug, Clone, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub name: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub is_installer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: u64,
    },
    ReadyToInstall {
        release: ReleaseInfo,
        file_path: PathBuf,
    },
    Installing(ReleaseInfo),
    Error(String),
}

impl UpdateStatus {
    pub fn release(&self) -> Option<&ReleaseInfo> {
        match self {
            Self::Available(r)
            | Self::Downloading { release: r, .. }
            | Self::ReadyToInstall { release: r, .. }
            | Self::Installing(r) => Some(r),
            _ => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Installing(_)
        )
    }
}

/// Faz parse de uma string de versão semver (ex: `"v1.6.8"`, `"1.6.8-beta.1"`) para `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = match parts.next() {
        Some(p) => p.parse::<u64>().ok()?,
        None => 0,
    };
    Some((major, minor, patch))
}

/// Retorna `true` se `candidate` for estritamente maior que `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn normalize_version_string(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

/// Verifica se o executável atual pertence a uma instalação feita pelo Inno Setup.
pub fn is_inno_setup_install() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    dir.join("unins000.exe").is_file()
}

/// Valida que uma URL de download pertence estritamente aos releases oficiais do repositório.
pub fn is_valid_download_url(url: &str) -> bool {
    url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
}

/// Seleciona o asset `.exe` mais adequado do release (instalador Inno Setup ou binário standalone).
pub fn select_release_asset(
    assets: &[GithubAsset],
    prefer_installer: bool,
) -> Option<(&GithubAsset, bool)> {
    let valid_exes: Vec<(&GithubAsset, bool)> = assets
        .iter()
        .filter(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".exe") && is_valid_download_url(&a.browser_download_url)
        })
        .map(|a| {
            let lower = a.name.to_ascii_lowercase();
            let is_setup = lower.ends_with("-setup.exe") || lower.contains("setup");
            (a, is_setup)
        })
        .collect();

    if prefer_installer {
        valid_exes
            .iter()
            .copied()
            .find(|(_, is_setup)| *is_setup)
            .or_else(|| valid_exes.first().copied())
    } else {
        valid_exes
            .iter()
            .copied()
            .find(|(_, is_setup)| !*is_setup)
            .or_else(|| valid_exes.first().copied())
    }
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let ua = format!("windows-rdp-manager/{}", build_info::APP_VERSION);
    reqwest::Client::builder()
        .user_agent(ua)
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Falha ao inicializar cliente HTTP: {e}"))
}

fn build_tokio_rt() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Falha ao inicializar runtime assíncrono: {e}"))
}

/// Consulta o último release no GitHub. Retorna `Ok(Some(ReleaseInfo))` se houver versão mais nova.
pub fn check_latest_release(current_version: &str) -> Result<Option<ReleaseInfo>, String> {
    let rt = build_tokio_rt()?;
    let client = build_http_client(Duration::from_secs(15))?;

    let release: Option<GithubReleaseResponse> = rt.block_on(async {
        let resp = client
            .get(GITHUB_LATEST_RELEASE_URL)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("Não foi possível conectar ao GitHub: {e}"))?;

        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(format!(
                "GitHub retornou erro HTTP {}",
                resp.status().as_u16()
            ));
        }

        let parsed = resp
            .json::<GithubReleaseResponse>()
            .await
            .map_err(|e| format!("Resposta inválida da API do GitHub: {e}"))?;
        Ok(Some(parsed))
    })?;

    let Some(release) = release else {
        return Ok(None);
    };

    if release.draft || release.prerelease {
        return Ok(None);
    }

    if !is_newer_version(current_version, &release.tag_name) {
        return Ok(None);
    }

    let prefer_installer = is_inno_setup_install();
    let Some((asset, is_installer)) = select_release_asset(&release.assets, prefer_installer)
    else {
        return Err("O último release no GitHub não possui um executável Windows compatível.".into());
    };

    let html_url = if release.html_url.starts_with(ALLOWED_HTML_PREFIX) {
        release.html_url
    } else {
        format!("{ALLOWED_HTML_PREFIX}releases/latest")
    };

    let version = normalize_version_string(&release.tag_name);
    let name = release
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("v{version}"));
    let notes = release.body.unwrap_or_default().trim().to_string();

    Ok(Some(ReleaseInfo {
        version,
        tag_name: release.tag_name,
        name,
        notes,
        html_url,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        is_installer,
    }))
}

fn update_temp_dir() -> PathBuf {
    std::env::temp_dir().join(UPDATE_TEMP_DIR_NAME)
}

/// Remove arquivos temporários de atualizações anteriores e backups `.old` do executável.
pub fn cleanup_old_update_files() {
    let dir = update_temp_dir();
    if dir.is_dir() {
        let _ = fs::remove_dir_all(&dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut old_os = exe.into_os_string();
        old_os.push(".old");
        let old_path = PathBuf::from(old_os);
        if old_path.is_file() {
            let _ = fs::remove_file(old_path);
        }
    }
}

/// Baixa o executável do release para uma pasta temporária, reportando progresso `(baixado, total)`.
pub fn download_release<F>(release: &ReleaseInfo, mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    if !is_valid_download_url(&release.download_url) {
        return Err("URL de download fora do repositório oficial.".into());
    }

    let safe_name = Path::new(&release.asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && s.to_ascii_lowercase().ends_with(".exe"))
        .ok_or_else(|| "Nome de arquivo do release inválido.".to_string())?;

    let dir = update_temp_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Falha ao criar pasta temporária de atualização: {e}"))?;

    let final_path = dir.join(safe_name);
    let part_path = dir.join(format!("{safe_name}.part"));
    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_file(&final_path);

    let rt = build_tokio_rt()?;
    let client = build_http_client(Duration::from_secs(300))?;
    let download_url = release.download_url.clone();
    let expected_size = release.asset_size;

    let download_res: Result<(), String> = rt.block_on(async {
        let mut resp = client
            .get(&download_url)
            .send()
            .await
            .map_err(|e| format!("Erro ao baixar atualização: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!(
                "Falha no download (HTTP {})",
                resp.status().as_u16()
            ));
        }

        let total = resp.content_length().unwrap_or(expected_size);
        let mut file = File::create(&part_path)
            .map_err(|e| format!("Falha ao criar arquivo temporário: {e}"))?;

        let mut downloaded: u64 = 0;
        let mut last_reported: u64 = 0;
        let mut header_checked = false;

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Erro durante o download: {e}"))?
        {
            if !header_checked && !chunk.is_empty() {
                if chunk.len() < 2 || &chunk[..2] != b"MZ" {
                    return Err("O arquivo baixado não é um executável Windows válido.".into());
                }
                header_checked = true;
            }
            file.write_all(&chunk)
                .map_err(|e| format!("Erro ao gravar arquivo de atualização: {e}"))?;
            downloaded += chunk.len() as u64;
            if downloaded.saturating_sub(last_reported) >= 128 * 1024 || downloaded == total {
                last_reported = downloaded;
                on_progress(downloaded, total);
            }
        }

        file.flush()
            .map_err(|e| format!("Erro ao finalizar gravação do arquivo: {e}"))?;

        if !header_checked || downloaded < 64 * 1024 {
            return Err("O arquivo baixado está incompleto ou corrompido.".into());
        }

        on_progress(downloaded, total.max(downloaded));
        Ok(())
    });

    if let Err(err) = download_res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Falha ao preparar arquivo baixado: {e}"))?;

    Ok(final_path)
}

fn escape_ps_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

/// Inicia um script auxiliar em segundo plano que aguarda o encerramento do processo atual,
/// aplica a atualização (via instalador silencioso ou substituição direta do `.exe`) e reinicia o app.
pub fn launch_updater_script(
    downloaded_path: &Path,
    is_installer: bool,
    relaunch_hidden: bool,
) -> Result<(), String> {
    if !downloaded_path.is_file() {
        return Err("Arquivo de atualização não encontrado.".into());
    }

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Não foi possível localizar o executável atual: {e}"))?;
    let pid = std::process::id();

    let dir = update_temp_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Falha ao acessar diretório temporário: {e}"))?;
    let script_path = dir.join("apply-update.ps1");

    let log_path = dir.join("update.log");
    let log_escaped = escape_ps_single_quoted(&log_path.to_string_lossy());
    let source_escaped = escape_ps_single_quoted(&downloaded_path.to_string_lossy());
    let target_escaped = escape_ps_single_quoted(&current_exe.to_string_lossy());
    let installer_flag = if is_installer { "$true" } else { "$false" };
    let hidden_flag = if relaunch_hidden { "$true" } else { "$false" };

    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$targetPid = {pid}
$sourceExe = '{source_escaped}'
$targetExe = '{target_escaped}'
$logFile = '{log_escaped}'
$isInstaller = {installer_flag}
$relaunchHidden = {hidden_flag}
$scriptPath = $MyInvocation.MyCommand.Path

function Write-Log([string]$msg) {{
    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'
    Add-Content -LiteralPath $logFile -Value "[$ts] $msg" -ErrorAction SilentlyContinue
}}

try {{
    Write-Log "Iniciando atualização (PID=$targetPid, installer=$isInstaller)"
    for ($i = 0; $i -lt 60; $i++) {{
        if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) {{
            break
        }}
        Start-Sleep -Milliseconds 500
    }}
    Start-Sleep -Milliseconds 400

    if ($isInstaller) {{
        Write-Log "Executando instalador silencioso: $sourceExe"
        $proc = Start-Process -FilePath $sourceExe -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/FORCE' -PassThru -Wait
        Write-Log "Instalador finalizado com ExitCode=$($proc.ExitCode)"
        if (($null -eq $proc.ExitCode -or $proc.ExitCode -eq 0) -and (Test-Path -LiteralPath $targetExe)) {{
            if ($relaunchHidden) {{
                Start-Process -FilePath $targetExe -ArgumentList '--hidden'
            }} else {{
                Start-Process -FilePath $targetExe
            }}
        }}
    }} else {{
        Write-Log "Substituindo binário standalone: $targetExe"
        $backupExe = "$targetExe.old"
        $replaced = $false
        for ($i = 0; $i -lt 30; $i++) {{
            try {{
                if (Test-Path -LiteralPath $backupExe) {{
                    Remove-Item -LiteralPath $backupExe -Force -ErrorAction SilentlyContinue
                }}
                Move-Item -LiteralPath $targetExe -Destination $backupExe -Force
                Copy-Item -LiteralPath $sourceExe -Destination $targetExe -Force
                $replaced = $true
                break
            }} catch {{
                Start-Sleep -Milliseconds 500
            }}
        }}
        if (-not $replaced -and (Test-Path -LiteralPath $backupExe) -and -not (Test-Path -LiteralPath $targetExe)) {{
            Move-Item -LiteralPath $backupExe -Destination $targetExe -Force -ErrorAction SilentlyContinue
        }}
        Write-Log "Substituição concluída (replaced=$replaced)"
        if (Test-Path -LiteralPath $targetExe) {{
            if ($relaunchHidden) {{
                Start-Process -FilePath $targetExe -ArgumentList '--hidden'
            }} else {{
                Start-Process -FilePath $targetExe
            }}
        }}
        Remove-Item -LiteralPath $backupExe -Force -ErrorAction SilentlyContinue
    }}

    Remove-Item -LiteralPath $sourceExe -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $scriptPath -Force -ErrorAction SilentlyContinue
}} catch {{
    Write-Log "ERRO: $($_.Exception.Message)"
}}
"#
    );

    // BOM UTF-8 garante que o Windows PowerShell 5.1 interprete corretamente caminhos com acentos
    let script_with_bom = format!("\u{FEFF}{script}");
    fs::write(&script_path, script_with_bom)
        .map_err(|e| format!("Falha ao criar script de atualização: {e}"))?;

    spawn_hidden_powershell(&script_path)?;

    Ok(())
}

/// Executa um script `.ps1` em processo desacoplado e sem janela de console.
pub fn spawn_hidden_powershell(script_path: &Path) -> Result<(), String> {
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(|e| format!("Falha ao iniciar processo de atualização: {e}"))?;
    Ok(())
}

/// Formata tamanho em bytes de forma legível (ex: `12.4 MB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} B")
    }
}

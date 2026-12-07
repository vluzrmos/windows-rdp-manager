use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::build_info;
use crate::models::{CachedAsset, CachedRelease, UpdateCheckState};

/// Página HTML do último release: responde `302` para `.../releases/tag/<tag>` e não consome
/// o rate limit de 60 req/h da `api.github.com`.
pub const GITHUB_LATEST_RELEASE_PAGE_URL: &str =
    "https://github.com/vluzrmos/windows-rdp-manager/releases/latest";
pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/vluzrmos/windows-rdp-manager/releases/latest";
pub const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/vluzrmos/windows-rdp-manager/releases/download/";
pub const ALLOWED_HTML_PREFIX: &str = "https://github.com/vluzrmos/windows-rdp-manager/";

/// Nomes estáveis (sem versão/build) publicados em todo release, usados no fallback sem API.
pub const STABLE_SETUP_ASSET_NAME: &str = "Windows-RDP-Manager-win-x64-setup.exe";
pub const STABLE_STANDALONE_ASSET_NAME: &str = "Windows-RDP-Manager-win-x64.exe";

/// Intervalo mínimo entre verificações automáticas (12h).
pub const UPDATE_CHECK_INTERVAL_SECS: u64 = 12 * 60 * 60;
/// Período em que o timer acorda só para conferir se a janela de 12h expirou.
pub const UPDATE_TIMER_TICK_SECS: u64 = 60 * 60;
const STARTUP_CHECK_BASE_DELAY_SECS: u64 = 45;
const MAX_BACKOFF_SECS: u64 = 24 * 60 * 60;
const DEFAULT_BACKOFF_SECS: u64 = 60 * 60;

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
    build_http_client_with_redirect(timeout, reqwest::redirect::Policy::default())
}

fn build_http_client_with_redirect(
    timeout: Duration,
    redirect: reqwest::redirect::Policy,
) -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let ua = format!("windows-rdp-manager/{}", build_info::APP_VERSION);
    reqwest::Client::builder()
        .user_agent(ua)
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .redirect(redirect)
        .build()
        .map_err(|e| format!("Falha ao inicializar cliente HTTP: {e}"))
}

fn build_tokio_rt() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Falha ao inicializar runtime assíncrono: {e}"))
}

/// Unix (segundos) atual.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Atraso inicial da verificação automática no startup: `45s + (pid % 60)s`.
///
/// O jitter evita que várias instâncias/apps iniciados juntos consultem o GitHub no mesmo segundo.
pub fn startup_check_delay_secs(pid: u32) -> u64 {
    STARTUP_CHECK_BASE_DELAY_SECS + u64::from(pid % 60)
}

/// Regra de agendamento das verificações automáticas: só checa se a janela de 12h expirou
/// desde `last_update_check` e não há backoff ativo.
///
/// Um `last_update_check` no futuro (relógio voltou) é tratado como janela expirada.
pub fn should_auto_check(state: &UpdateCheckState, now: u64) -> bool {
    if now < state.update_backoff_until {
        return false;
    }
    if state.last_update_check > now {
        return true;
    }
    now - state.last_update_check >= UPDATE_CHECK_INTERVAL_SECS
}

/// Calcula até quando suspender chamadas ao GitHub após um `403`/`429`.
///
/// Ordem: `Retry-After` (segundos, limitado a 60..=86400) → `X-RateLimit-Reset` futuro
/// (`min(reset + 5, now + 86400)`) → `now + 3600`.
pub fn compute_backoff_until(
    now: u64,
    retry_after: Option<&str>,
    ratelimit_reset: Option<&str>,
) -> u64 {
    if let Some(secs) = retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
        return now + secs.clamp(60, MAX_BACKOFF_SECS);
    }
    if let Some(reset) = ratelimit_reset.and_then(|v| v.trim().parse::<u64>().ok())
        && reset > now
    {
        return reset.saturating_add(5).min(now + MAX_BACKOFF_SECS);
    }
    now + DEFAULT_BACKOFF_SECS
}

/// Extrai a tag do header `Location` de `releases/latest` (ex.: `.../releases/tag/v1.6.15`).
///
/// Descarta `?query`, `#fragment` e barra final. Retorna `None` se a URL não apontar para
/// `/releases/tag/<tag>` ou se a tag tiver caracteres inesperados.
pub fn extract_tag_from_location(location: &str) -> Option<String> {
    const MARKER: &str = "/releases/tag/";
    let location = location.trim();
    let end = location.find(['?', '#']).unwrap_or(location.len());
    let without_query = &location[..end];
    let start = without_query.rfind(MARKER)? + MARKER.len();
    let tag = without_query[start..].trim_end_matches('/');
    let valid = !tag.is_empty()
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    valid.then(|| tag.to_string())
}

/// Nome estável do asset publicado em todo release (ver `.github/workflows/release.yml`).
pub fn fallback_asset_name(is_installer: bool) -> &'static str {
    if is_installer {
        STABLE_SETUP_ASSET_NAME
    } else {
        STABLE_STANDALONE_ASSET_NAME
    }
}

/// URL determinística de download: `.../releases/download/<tag>/<asset>`.
pub fn fallback_download_url(tag: &str, asset_name: &str) -> String {
    format!("{ALLOWED_DOWNLOAD_PREFIX}{tag}/{asset_name}")
}

/// Monta um `ReleaseInfo` sem depender da API do GitHub (sem notas e sem tamanho conhecido).
pub fn fallback_release_info(tag: &str, prefer_installer: bool) -> ReleaseInfo {
    let version = normalize_version_string(tag);
    let asset_name = fallback_asset_name(prefer_installer).to_string();
    ReleaseInfo {
        name: format!("v{version}"),
        version,
        tag_name: tag.to_string(),
        notes: String::new(),
        html_url: format!("{ALLOWED_HTML_PREFIX}releases/tag/{tag}"),
        download_url: fallback_download_url(tag, &asset_name),
        asset_name,
        asset_size: 0,
        is_installer: prefer_installer,
    }
}

/// Converte o release (da API ou do cache) em `ReleaseInfo`, se tiver um `.exe` compatível.
fn release_info_from_cached(cached: &CachedRelease, prefer_installer: bool) -> Option<ReleaseInfo> {
    let assets: Vec<GithubAsset> = cached
        .assets
        .iter()
        .map(|a| GithubAsset {
            name: a.name.clone(),
            browser_download_url: a.browser_download_url.clone(),
            size: a.size,
        })
        .collect();
    let (asset, is_installer) = select_release_asset(&assets, prefer_installer)?;

    let html_url = if cached.html_url.starts_with(ALLOWED_HTML_PREFIX) {
        cached.html_url.clone()
    } else {
        format!("{ALLOWED_HTML_PREFIX}releases/tag/{}", cached.tag_name)
    };
    let version = normalize_version_string(&cached.tag_name);
    let name = if cached.name.trim().is_empty() {
        format!("v{version}")
    } else {
        cached.name.clone()
    };

    Some(ReleaseInfo {
        version,
        tag_name: cached.tag_name.clone(),
        name,
        notes: cached.notes.trim().to_string(),
        html_url,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        is_installer,
    })
}

fn header_str(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

fn is_rate_limited(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
}

enum ApiOutcome {
    Fresh(CachedRelease, Option<String>),
    NotModified,
    RateLimited(u64),
    Failed,
}

/// Verifica se há versão mais nova que `current_version`, atualizando `state` (o chamador persiste).
///
/// 1. `HEAD github.com/.../releases/latest` sem seguir redirect; a tag vem do `Location`.
///    Sem tag mais nova → encerra sem tocar em `api.github.com`.
/// 2. Só com tag mais nova (e fora de backoff) consulta a API com `If-None-Match` para
///    enriquecer (notas, URLs exatas). Qualquer falha da API cai no fallback determinístico.
pub fn check_latest_release(
    current_version: &str,
    state: &mut UpdateCheckState,
    now: u64,
) -> Result<Option<ReleaseInfo>, String> {
    state.last_update_check = now;

    let rt = build_tokio_rt()?;
    let head_client = build_http_client_with_redirect(
        Duration::from_secs(15),
        reqwest::redirect::Policy::none(),
    )?;

    let head = rt.block_on(async {
        head_client
            .head(GITHUB_LATEST_RELEASE_PAGE_URL)
            .send()
            .await
            .map_err(|e| format!("Não foi possível conectar ao GitHub: {e}"))
    })?;

    let status = head.status();
    if is_rate_limited(status) {
        state.update_backoff_until = compute_backoff_until(
            now,
            header_str(head.headers(), "retry-after").as_deref(),
            header_str(head.headers(), "x-ratelimit-reset").as_deref(),
        );
        return Err(format!(
            "GitHub limitou temporariamente as consultas (HTTP {}). Tente mais tarde.",
            status.as_u16()
        ));
    }
    if !status.is_redirection() {
        // 200 (sem releases publicados), 404 ou inesperado: nada a fazer.
        return Ok(None);
    }
    let Some(tag) = header_str(head.headers(), "location")
        .as_deref()
        .and_then(extract_tag_from_location)
    else {
        return Ok(None);
    };
    if !is_newer_version(current_version, &tag) {
        return Ok(None);
    }

    let prefer_installer = is_inno_setup_install();
    let fallback = fallback_release_info(&tag, prefer_installer);

    if now < state.update_backoff_until {
        return Ok(Some(fallback));
    }

    let api_client = build_http_client(Duration::from_secs(15))?;
    let etag = state
        .cached_release
        .as_ref()
        .and(state.last_update_etag.clone());

    let outcome = rt.block_on(async {
        let mut req = api_client
            .get(GITHUB_LATEST_RELEASE_URL)
            .header("Accept", "application/vnd.github+json");
        if let Some(etag) = &etag {
            req = req.header("If-None-Match", etag.as_str());
        }
        let Ok(resp) = req.send().await else {
            return ApiOutcome::Failed;
        };
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return ApiOutcome::NotModified;
        }
        if is_rate_limited(status) {
            return ApiOutcome::RateLimited(compute_backoff_until(
                now,
                header_str(resp.headers(), "retry-after").as_deref(),
                header_str(resp.headers(), "x-ratelimit-reset").as_deref(),
            ));
        }
        if !status.is_success() {
            return ApiOutcome::Failed;
        }
        let new_etag = header_str(resp.headers(), "etag");
        match resp.json::<GithubReleaseResponse>().await {
            Ok(r) if !r.draft && !r.prerelease => ApiOutcome::Fresh(
                CachedRelease {
                    tag_name: r.tag_name,
                    name: r.name.unwrap_or_default(),
                    notes: r.body.unwrap_or_default(),
                    html_url: r.html_url,
                    assets: r
                        .assets
                        .into_iter()
                        .map(|a| CachedAsset {
                            name: a.name,
                            browser_download_url: a.browser_download_url,
                            size: a.size,
                        })
                        .collect(),
                },
                new_etag,
            ),
            _ => ApiOutcome::Failed,
        }
    });

    match outcome {
        ApiOutcome::Fresh(cached, new_etag) => {
            state.last_update_etag = new_etag;
            state.cached_release = Some(cached);
        }
        ApiOutcome::NotModified => {}
        ApiOutcome::RateLimited(until) => {
            state.update_backoff_until = until;
            return Ok(Some(fallback));
        }
        ApiOutcome::Failed => return Ok(Some(fallback)),
    }

    // Usa os dados da API apenas se forem do mesmo release apontado pelo HEAD.
    let enriched = state
        .cached_release
        .as_ref()
        .filter(|c| normalize_version_string(&c.tag_name) == normalize_version_string(&tag))
        .and_then(|c| release_info_from_cached(c, prefer_installer));

    Ok(Some(enriched.unwrap_or(fallback)))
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

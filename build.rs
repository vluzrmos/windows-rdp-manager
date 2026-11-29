use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    println!("cargo:rerun-if-changed=native/RdpHost");
    println!("cargo:rerun-if-changed=build/icon.ico");
    println!("cargo:rerun-if-changed=.build-number");
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");

    let build_number = read_build_number(&manifest_dir);
    println!("cargo:rustc-env=APP_BUILD_NUMBER={}", build_number);
    println!("cargo:rustc-env=APP_BUILD_DATE={}", current_iso_utc());

    compile_rdphost(&manifest_dir, &out_dir);
    embed_windows_resources(&manifest_dir, &build_number);
}

fn read_build_number(manifest_dir: &Path) -> String {
    if let Ok(run_num) = env::var("GITHUB_RUN_NUMBER") {
        let trimmed = run_num.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let counter_path = manifest_dir.join(".build-number");
    if let Ok(content) = fs::read_to_string(counter_path) {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

fn current_iso_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    // Civil date from Unix days (Howard Hinnant algorithm)
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", year, m, d, hour, min, sec)
}

fn find_csc() -> PathBuf {
    let windir = env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let candidates = [
        Path::new(&windir)
            .join("Microsoft.NET")
            .join("Framework64")
            .join("v4.0.30319")
            .join("csc.exe"),
        Path::new(&windir)
            .join("Microsoft.NET")
            .join("Framework")
            .join("v4.0.30319")
            .join("csc.exe"),
    ];
    candidates
        .into_iter()
        .find(|p| p.exists())
        .expect("csc.exe do .NET Framework 4.x não encontrado")
}

fn compile_rdphost(manifest_dir: &Path, out_dir: &Path) {
    let src_dir = manifest_dir.join("native").join("RdpHost");
    let icon_path = manifest_dir.join("build").join("icon.ico");
    let manifest_path = src_dir.join("app.manifest");
    let out_exe = out_dir.join("RdpHost.exe");

    let mut cs_files: Vec<PathBuf> = fs::read_dir(&src_dir)
        .expect("Falha ao ler native/RdpHost")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("cs"))
        .collect();
    cs_files.sort();
    assert!(!cs_files.is_empty(), "Nenhum arquivo .cs encontrado em native/RdpHost");

    let csc = find_csc();
    let mut cmd = Command::new(csc);
    cmd.arg("/nologo")
        .arg("/target:winexe")
        .arg("/platform:x64")
        .arg("/optimize+")
        .arg(format!("/out:{}", out_exe.display()))
        .arg(format!("/win32icon:{}", icon_path.display()))
        .arg(format!("/win32manifest:{}", manifest_path.display()))
        .arg("/r:System.dll")
        .arg("/r:System.Core.dll")
        .arg("/r:System.Drawing.dll")
        .arg("/r:System.Windows.Forms.dll")
        .arg("/r:System.Web.Extensions.dll")
        .arg("/r:Microsoft.CSharp.dll");
    for f in &cs_files {
        cmd.arg(f);
    }

    let status = cmd.status().expect("Falha ao executar csc.exe");
    assert!(status.success(), "Compilação de RdpHost.exe falhou");

    // Copia RdpHost.exe para target/{profile}/RdpHost.exe (e target/{profile}/deps/)
    if let Some(target_profile_dir) = out_dir
        .ancestors()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("build"))
        .and_then(|p| p.parent())
    {
        let dest = target_profile_dir.join("RdpHost.exe");
        fs::copy(&out_exe, &dest).expect("Falha ao copiar RdpHost.exe para target/{profile}");
        let deps_dir = target_profile_dir.join("deps");
        if deps_dir.exists() {
            let _ = fs::copy(&out_exe, deps_dir.join("RdpHost.exe"));
        }
    }
}

fn embed_windows_resources(manifest_dir: &Path, build_number: &str) {
    let icon_path = manifest_dir.join("build").join("icon.ico");
    let mut res = winresource::WindowsResource::new();
    if icon_path.exists() {
        res.set_icon(icon_path.to_str().unwrap());
    }
    res.set("ProductName", "Windows RDP Manager");
    res.set(
        "FileDescription",
        "Windows RDP Manager - Gerenciador de conexões RDP",
    );
    res.set("CompanyName", "Vagner Luz do Carmo");
    res.set(
        "LegalCopyright",
        "Copyright (c) 2025-2026 Vagner Luz do Carmo (MIT)",
    );
    res.set("OriginalFilename", "windows-rdp-manager.exe");
    res.set("InternalName", "windows-rdp-manager");
    if let Ok(ver) = env::var("CARGO_PKG_VERSION") {
        let build = if build_number.is_empty() { "0" } else { build_number };
        res.set("FileVersion", &format!("{ver}.{build}"));
        res.set("ProductVersion", &format!("{ver}.{build}"));
    }
    res.compile().expect("Falha ao compilar recursos Win32");
}

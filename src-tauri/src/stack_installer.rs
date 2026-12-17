use crate::config::{atomic_write_file, validate_manifest_url, BrixelConfig};
use crate::php_config::{
    ensure_php_ini, scan_installed_versions, set_extension_in_ini_text,
    set_ini_directive_in_text, switch_php_version,
};
use crate::process::{
    apache_httpd_exe, find_apache_installation, find_mysql_installation,
    generate_brixel_httpd_conf, mysql_mysqld_exe, test_apache_config, ProcessManager,
};
use crate::updater::{safe_extract_zip, verify_file_sha256, BrixelManifest, ManifestBinaryPackage};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/copalkent/brixel/main/manifest.json";

pub const DEFAULT_PHP_EXTENSIONS: &[&str] = &[
    "curl",
    "fileinfo",
    "gd",
    "mbstring",
    "mysqli",
    "openssl",
    "pdo_mysql",
    "zip",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirstRunStatus {
    pub needs_setup: bool,
    pub dismissed: bool,
    pub root_path: String,
    pub apache_found: bool,
    pub php_found: bool,
    pub mysql_found: bool,
    pub missing_components: Vec<String>,
    pub manifest_url: Option<String>,
}

pub type StackSetupStatus = FirstRunStatus;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackInstallSummary {
    pub root_path: String,
    pub php_folder: Option<String>,
    pub apache_folder: Option<String>,
    pub mysql_folder: Option<String>,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackInstallProgress {
    pub phase: String, // "resolving" | "downloading" | "verifying" | "extracting" | "configuring" | "complete" | "error"
    pub step: u8,
    pub total_steps: u8,
    pub label: String,
    pub package: Option<String>,
    pub percent: Option<u8>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ResolvedStackPlan {
    pub php: ManifestBinaryPackage,
    pub apache: ManifestBinaryPackage,
    pub mysql: ManifestBinaryPackage,
}

/// Checks whether `bin/apache/`, `bin/php/`, and `bin/mysql/` each have at least one valid executable.
pub fn check_first_run_status(cfg: &BrixelConfig) -> FirstRunStatus {
    let inv = scan_installed_versions(cfg);
    let apache_found = !inv.apache.is_empty();
    let php_found = !inv.php.is_empty();
    let mysql_found = !inv.mysql.is_empty();

    let mut missing_components = Vec::new();
    if !apache_found {
        missing_components.push("apache".to_string());
    }
    if !php_found {
        missing_components.push("php".to_string());
    }
    if !mysql_found {
        missing_components.push("mysql".to_string());
    }

    let manifest_url = cfg
        .manifest_url
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    FirstRunStatus {
        needs_setup: !missing_components.is_empty(),
        dismissed: cfg.first_launch_completed,
        root_path: cfg.root_path.clone(),
        apache_found,
        php_found,
        mysql_found,
        missing_components,
        manifest_url,
    }
}

pub fn check_stack_setup_status(cfg: &BrixelConfig) -> StackSetupStatus {
    check_first_run_status(cfg)
}

/// Initializes `php.ini` from `php.ini-development` (if missing), sets `extension_dir = "ext"`,
/// `session.upload_progress.enabled = 0`, and enables essential default extensions.
pub fn initialize_default_php_ini(php_dir: &Path) -> Result<PathBuf, String> {
    let ini_path = ensure_php_ini(php_dir)?;
    let raw = fs::read_to_string(&ini_path)
        .map_err(|e| format!("Failed to read {}: {e}", ini_path.display()))?;

    let mut updated = set_ini_directive_in_text(&raw, "extension_dir", "\"ext\"");
    updated = set_ini_directive_in_text(&updated, "session.upload_progress.enabled", "0");
    for ext in DEFAULT_PHP_EXTENSIONS {
        updated = set_extension_in_ini_text(&updated, ext, true);
    }

    atomic_write_file(&ini_path, updated.as_bytes())?;
    Ok(ini_path)
}

/// Validates that a `ResolvedStackPlan` has non-empty HTTPS/HTTP URLs and valid 64-char hex SHA-256 checksums.
pub fn validate_stack_plan(plan: &ResolvedStackPlan) -> Result<(), String> {
    for (label, pkg) in [
        ("PHP", &plan.php),
        ("Apache", &plan.apache),
        ("MySQL", &plan.mysql),
    ] {
        if !(pkg.url.starts_with("https://") || pkg.url.starts_with("http://")) {
            return Err(format!("{label} package URL must use HTTP or HTTPS."));
        }
        let sha = pkg.sha256.trim();
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!(
                "{label} package SHA-256 checksum is invalid (expected 64 hex chars)."
            ));
        }
    }
    Ok(())
}

fn emit_stack_progress(
    app: Option<&AppHandle>,
    step: u8,
    total_steps: u8,
    phase: &str,
    percent: u8,
    label: &str,
) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "stack-install-progress",
            &StackInstallProgress {
                phase: phase.to_string(),
                step,
                total_steps,
                label: label.to_string(),
                package: None,
                percent: Some(percent),
                downloaded_bytes: 0,
                total_bytes: None,
            },
        );
    }
}

fn find_bundled_zip(resource_stack_dir: &Path, prefix: &str) -> Option<(String, PathBuf)> {
    let entries = fs::read_dir(resource_stack_dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if lower.starts_with(prefix) && lower.ends_with(".zip") {
                let folder = name.trim_end_matches(".zip").trim_end_matches(".ZIP").to_string();
                return Some((folder, p));
            }
        }
    }
    None
}

async fn resolve_default_stack_plan(cfg: &BrixelConfig) -> Result<ResolvedStackPlan, String> {
    let manifest_url = validate_manifest_url(&cfg.manifest_url)?
        .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_string());

    let client = reqwest::Client::builder()
        .user_agent("Brixel/0.1")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(&manifest_url)
        .send()
        .await
        .map_err(|_| {
            "Stack manifest not found yet. Publish manifest.json to your repo or extract Apache, PHP, and MySQL into C:\\Brixel\\bin\\.".to_string()
        })?;
    if !resp.status().is_success() {
        return Err(
            "Stack manifest not found yet. Publish manifest.json to your repo or extract Apache, PHP, and MySQL into C:\\Brixel\\bin\\.".to_string()
        );
    }
    let manifest: BrixelManifest = resp
        .json()
        .await
        .map_err(|e| format!("Invalid manifest.json format: {e}"))?;

    let php = manifest
        .php
        .into_iter()
        .find(|p| p.thread_safe.unwrap_or(true) && p.arch.as_deref().unwrap_or("x64").eq_ignore_ascii_case("x64"))
        .ok_or_else(|| "Manifest does not contain a Windows x64 Thread Safe PHP package.".to_string())?;

    let apache = manifest
        .apache
        .into_iter()
        .find(|a| a.arch.as_deref().unwrap_or("x64").eq_ignore_ascii_case("x64"))
        .ok_or_else(|| "Manifest does not contain a Windows x64 Apache package.".to_string())?;

    let mysql = manifest
        .mysql
        .into_iter()
        .find(|m| m.arch.as_deref().unwrap_or("x64").eq_ignore_ascii_case("x64"))
        .ok_or_else(|| "Manifest does not contain a Windows x64 MySQL package.".to_string())?;

    let plan = ResolvedStackPlan { php, apache, mysql };
    validate_stack_plan(&plan)?;
    Ok(plan)
}

async fn download_verify_extract(
    app: Option<&AppHandle>,
    downloads_dir: &Path,
    dest_parent: &Path,
    pkg: &ManifestBinaryPackage,
    default_folder: &str,
    step: u8,
    total_steps: u8,
    label: &str,
) -> Result<String, String> {
    let folder = pkg
        .folder_name
        .clone()
        .unwrap_or_else(|| default_folder.to_string());
    let dest_dir = dest_parent.join(&folder);
    if dest_dir.exists() {
        return Ok(folder);
    }

    fs::create_dir_all(downloads_dir)
        .map_err(|e| format!("Failed to create downloads dir: {e}"))?;
    let zip_path = downloads_dir.join(format!("{folder}.zip"));

    emit_stack_progress(
        app,
        step,
        total_steps,
        "downloading",
        ((step.saturating_sub(1)) * 100 / total_steps).min(95),
        &format!("Downloading {label} ({step}/{total_steps})..."),
    );

    let client = reqwest::Client::builder()
        .user_agent("Brixel/0.1")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(&pkg.url)
        .send()
        .await
        .map_err(|e| format!("Failed downloading {label}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{label} download returned HTTP {}", resp.status()));
    }

    let mut stream = resp.bytes_stream();
    {
        let mut out_file = File::create(&zip_path)
            .map_err(|e| format!("Failed to create {}: {e}", zip_path.display()))?;
        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    let _ = fs::remove_file(&zip_path);
                    return Err(format!("Download interrupted for {label}: {e}"));
                }
            };
            if let Err(e) = out_file.write_all(&chunk) {
                let _ = fs::remove_file(&zip_path);
                return Err(format!("Failed writing {label} archive: {e}"));
            }
        }
        out_file
            .flush()
            .map_err(|e| format!("Failed flushing {label} archive: {e}"))?;
    }

    emit_stack_progress(
        app,
        step,
        total_steps,
        "verifying",
        ((step * 100) / total_steps).saturating_sub(10),
        &format!("Verifying {label} SHA-256..."),
    );

    if let Err(err) = verify_file_sha256(&zip_path, &pkg.sha256) {
        let _ = fs::remove_file(&zip_path);
        return Err(err);
    }

    emit_stack_progress(
        app,
        step,
        total_steps,
        "extracting",
        ((step * 100) / total_steps).saturating_sub(5),
        &format!("Extracting {label}..."),
    );

    if let Err(err) = safe_extract_zip(&zip_path, &dest_dir) {
        let _ = fs::remove_dir_all(&dest_dir);
        let _ = fs::remove_file(&zip_path);
        return Err(err);
    }

    let _ = fs::remove_file(&zip_path);
    Ok(folder)
}

/// Downloads, verifies SHA-256, extracts, and auto-configures PHP, Apache, and MySQL.
pub async fn install_default_stack(
    app: Option<&AppHandle>,
    cfg: &mut BrixelConfig,
    _process_mgr: &ProcessManager,
) -> Result<StackInstallSummary, String> {
    let root = PathBuf::from(&cfg.root_path);
    let downloads_dir = root.join("tmp").join("downloads");

    // 1. Check local bundled archives in resources/stack/ first (offline-capable)
    if let Some(handle) = app {
        if let Ok(res_dir) = handle.path().resource_dir() {
            let stack_res = res_dir.join("resources").join("stack");
            if stack_res.is_dir() {
                if let (Some((php_f, php_z)), Some((ap_f, ap_z)), Some((my_f, my_z))) = (
                    find_bundled_zip(&stack_res, "php"),
                    find_bundled_zip(&stack_res, "httpd"),
                    find_bundled_zip(&stack_res, "mysql"),
                ) {
                    emit_stack_progress(app, 1, 4, "extracting", 20, "Extracting bundled PHP...");
                    safe_extract_zip(&php_z, &root.join("bin").join("php").join(&php_f))?;
                    emit_stack_progress(app, 2, 4, "extracting", 45, "Extracting bundled Apache...");
                    safe_extract_zip(&ap_z, &root.join("bin").join("apache").join(&ap_f))?;
                    emit_stack_progress(app, 3, 4, "extracting", 70, "Extracting bundled MySQL...");
                    safe_extract_zip(&my_z, &root.join("bin").join("mysql").join(&my_f))?;
                    emit_stack_progress(app, 4, 4, "configuring", 90, "Configuring bundled stack...");
                    configure_installed_stack(cfg, &php_f, &ap_f, &my_f)?;
                    emit_stack_progress(app, 4, 4, "complete", 100, "Bundled stack installed.");
                    return Ok(StackInstallSummary {
                        php_folder: Some(php_f.clone()),
                        apache_folder: Some(ap_f.clone()),
                        mysql_folder: Some(my_f.clone()),
                        root_path: cfg.root_path.clone(),
                        source: "bundled".to_string(),
                        message: format!("Installed bundled {php_f}, {ap_f}, and {my_f}."),
                    });
                }
            }
        }
    }

    emit_stack_progress(app, 0, 4, "resolving", 5, "Resolving compatible Windows x64 stack...");
    let plan = resolve_default_stack_plan(cfg).await.inspect_err(|e| {
        emit_stack_progress(app, 0, 4, "error", 0, e);
    })?;

    let php_folder = download_verify_extract(
        app,
        &downloads_dir,
        &root.join("bin").join("php"),
        &plan.php,
        &format!("php-{}-Win32-vs17-x64", plan.php.version),
        1,
        4,
        &format!("PHP {}", plan.php.version),
    )
    .await
    .inspect_err(|e| emit_stack_progress(app, 1, 4, "error", 0, e))?;

    let apache_folder = download_verify_extract(
        app,
        &downloads_dir,
        &root.join("bin").join("apache"),
        &plan.apache,
        &format!("httpd-{}-win64-VS17", plan.apache.version),
        2,
        4,
        &format!("Apache {}", plan.apache.version),
    )
    .await
    .inspect_err(|e| emit_stack_progress(app, 2, 4, "error", 0, e))?;

    let mysql_folder = download_verify_extract(
        app,
        &downloads_dir,
        &root.join("bin").join("mysql"),
        &plan.mysql,
        &format!("mysql-{}-winx64", plan.mysql.version),
        3,
        4,
        &format!("MySQL {}", plan.mysql.version),
    )
    .await
    .inspect_err(|e| emit_stack_progress(app, 3, 4, "error", 0, e))?;

    emit_stack_progress(
        app,
        4,
        4,
        "configuring",
        90,
        "Configuring PHP, Apache, and initializing MySQL data directory...",
    );

    configure_installed_stack(cfg, &php_folder, &apache_folder, &mysql_folder)?;

    emit_stack_progress(
        app,
        4,
        4,
        "complete",
        100,
        "Default stack installed and configured.",
    );

    Ok(StackInstallSummary {
        root_path: cfg.root_path.clone(),
        php_folder: Some(php_folder.clone()),
        apache_folder: Some(apache_folder.clone()),
        mysql_folder: Some(mysql_folder.clone()),
        source: "manifest".to_string(),
        message: format!("Installed {php_folder}, {apache_folder}, and {mysql_folder}."),
    })
}

fn configure_installed_stack(
    cfg: &mut BrixelConfig,
    php_folder: &str,
    apache_folder: &str,
    mysql_folder: &str,
) -> Result<(), String> {
    let root = PathBuf::from(&cfg.root_path);
    let php_dir = root.join("bin").join("php").join(php_folder);
    initialize_default_php_ini(&php_dir)?;

    cfg.active_apache_version = Some(apache_folder.to_string());
    cfg.active_mysql_version = Some(mysql_folder.to_string());

    // Generates mod_php.conf, updates bin/active-php junction, and runs httpd.exe -t
    switch_php_version(cfg, php_folder)?;

    if let Ok((_, apache_dir)) = find_apache_installation(&root, Some(apache_folder)) {
        if let Some(httpd_exe) = apache_httpd_exe(&apache_dir) {
            let conf_path = generate_brixel_httpd_conf(cfg, &apache_dir)?;
            test_apache_config(&httpd_exe, &conf_path)?;
        }
    }

    initialize_mysql_data_dir(&root, mysql_folder)?;
    Ok(())
}

fn initialize_mysql_data_dir(root: &Path, mysql_folder: &str) -> Result<(), String> {
    let (_, mysql_dir) = find_mysql_installation(root, Some(mysql_folder))?;
    let mysqld_exe = mysql_mysqld_exe(&mysql_dir)
        .ok_or_else(|| format!("mysqld.exe not found in {}", mysql_dir.display()))?;

    let data_dir = root.join("data").join(mysql_folder);
    fs::create_dir_all(&data_dir)
        .map_err(|e| format!("Failed to create MySQL data dir: {e}"))?;

    if !data_dir.join("mysql").exists() {
        let mut cmd = Command::new(&mysqld_exe);
        cmd.arg("--initialize-insecure")
            .arg(format!("--basedir={}", mysql_dir.to_string_lossy().replace('\\', "/")))
            .arg(format!("--datadir={}", data_dir.to_string_lossy().replace('\\', "/")));
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd
            .output()
            .map_err(|e| format!("Failed to initialize MySQL data directory: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "MySQL initialization failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    Ok(())
}

/// Finds the best PHP subfolder for import: prefers a Thread Safe build
/// (`php8apache2_4.dll` present) so Apache can load PHP as a module, newest folder first.
fn find_php_subdir_for_import(base: &Path) -> Option<(String, PathBuf)> {
    let entries = fs::read_dir(base).ok()?;
    let mut candidates: Vec<(bool, String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() && p.join("php.exe").is_file() {
                let is_ts = p.join("php8apache2_4.dll").is_file();
                Some((is_ts, e.file_name().to_string_lossy().to_string(), p))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.into_iter().next().map(|(_, name, path)| (name, path))
}

fn find_first_subdir_with_exe(base: &Path, rel_exe: &str) -> Option<(String, PathBuf)> {
    let entries = fs::read_dir(base).ok()?;
    let mut candidates: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() && p.join(rel_exe).is_file() {
                Some((e.file_name().to_string_lossy().to_string(), p))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next()
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("Failed to create {}: {e}", dst.display()))?;
    let entries = fs::read_dir(src)
        .map_err(|e| format!("Failed to read {}: {e}", src.display()))?;
    for entry in entries.flatten() {
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "Failed to copy {} to {}: {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::php_config::parse_enabled_extensions;
    use tempfile::tempdir;

    #[test]
    fn initializes_default_php_ini_with_essential_extensions() {
        let dir = tempdir().unwrap();
        let php_dir = dir.path().join("php-8.4.27-Win32-vs17-x64");
        fs::create_dir_all(&php_dir).unwrap();
        fs::write(
            php_dir.join("php.ini-development"),
            "[PHP]\n;extension_dir = \"ext\"\n;extension=curl\n;extension=mbstring\n;extension=openssl\n",
        )
        .unwrap();

        let ini_path = initialize_default_php_ini(&php_dir).unwrap();
        assert!(ini_path.is_file());
        let contents = fs::read_to_string(&ini_path).unwrap();
        let enabled = parse_enabled_extensions(&contents);
        for ext in DEFAULT_PHP_EXTENSIONS {
            assert!(enabled.contains(*ext), "Expected {ext} to be enabled");
        }
    }

    #[test]
    fn validates_stack_plan_urls_and_sha256() {
        let valid_pkg = ManifestBinaryPackage {
            version: "8.4.27".to_string(),
            folder_name: None,
            url: "https://example.com/php.zip".to_string(),
            sha256: "a".repeat(64),
            vs_build: Some("vs17".to_string()),
            arch: Some("x64".to_string()),
            thread_safe: Some(true),
            advisory: None,
        };
        let valid_plan = ResolvedStackPlan {
            php: valid_pkg.clone(),
            apache: valid_pkg.clone(),
            mysql: valid_pkg.clone(),
        };
        assert!(validate_stack_plan(&valid_plan).is_ok());

        let mut bad_sha = valid_plan.clone();
        bad_sha.php.sha256 = "not-a-sha".to_string();
        assert!(validate_stack_plan(&bad_sha).is_err());

        let mut bad_url = valid_plan;
        bad_url.apache.url = "ftp://bad.example.com/httpd.zip".to_string();
        assert!(validate_stack_plan(&bad_url).is_err());
    }

    #[test]
    fn first_run_status_reports_missing_components() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("Brixel");
        let cfg = crate::config::load_or_init_config(&root).unwrap();
        let status = check_first_run_status(&cfg);
        assert!(status.needs_setup);
        assert!(!status.apache_found);
        assert!(!status.php_found);
        assert!(!status.mysql_found);
        assert_eq!(status.missing_components.len(), 3);
        assert_eq!(status.root_path, cfg.root_path);
        assert!(status.manifest_url.is_none());
    }
}

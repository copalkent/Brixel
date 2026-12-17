use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DEFAULT_ROOT_PATH: &str = r"C:\Brixel";
pub const CONFIG_FILE_NAME: &str = "brixel.config.json";
pub const BOOTSTRAP_FILE_NAME: &str = "brixel-bootstrap.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinkedProject {
    pub name: String,
    pub path: String,
    pub domain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrixelConfig {
    pub root_path: String,
    pub projects_dir: Option<String>,
    pub linked_projects: Vec<LinkedProject>,
    pub active_php_version: Option<String>,
    pub active_apache_version: Option<String>,
    pub active_mysql_version: Option<String>,
    pub apache_port: u16,
    pub apache_ssl_port: u16,
    pub mysql_port: u16,
    pub manifest_url: Option<String>,
    pub auto_apply_same_branch_security_patches: bool,
    pub skipped_php_versions: Vec<String>,
    pub remind_later_until: Option<i64>,
    pub auto_update_hosts: bool,
    pub first_launch_completed: bool,
}

impl Default for BrixelConfig {
    fn default() -> Self {
        Self {
            root_path: DEFAULT_ROOT_PATH.to_string(),
            projects_dir: None,
            linked_projects: Vec::new(),
            active_php_version: None,
            active_apache_version: None,
            active_mysql_version: None,
            apache_port: 80,
            apache_ssl_port: 443,
            mysql_port: 3306,
            manifest_url: None,
            auto_apply_same_branch_security_patches: false,
            skipped_php_versions: Vec::new(),
            remind_later_until: None,
            auto_update_hosts: true,
            first_launch_completed: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BootstrapPointer {
    root_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectoryLayoutStatus {
    pub root_path: String,
    pub bin_apache: String,
    pub bin_mysql: String,
    pub bin_nginx: String,
    pub bin_php: String,
    pub active_php_junction: String,
    pub data_dir: String,
    pub sites_enabled: String,
    pub mod_php_conf: String,
    pub ssl_dir: String,
    pub tmp_dir: String,
    pub www_dir: String,
    pub effective_projects_dir: String,
}

/// Returns the app-local bootstrap pointer path under %LOCALAPPDATA%\Brixel (or temp fallback).
fn bootstrap_pointer_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local_app_data)
            .join("Brixel")
            .join(BOOTSTRAP_FILE_NAME)
    } else {
        std::env::temp_dir().join("Brixel").join(BOOTSTRAP_FILE_NAME)
    }
}

/// Resolves the configured portable root directory.
pub fn resolve_root_path() -> PathBuf {
    let pointer_path = bootstrap_pointer_path();
    if let Ok(raw) = fs::read_to_string(&pointer_path) {
        if let Ok(ptr) = serde_json::from_str::<BootstrapPointer>(&raw) {
            let trimmed = ptr.root_path.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    PathBuf::from(DEFAULT_ROOT_PATH)
}

/// Persists the portable root directory pointer so custom roots survive restarts.
pub fn save_root_pointer(root_path: &Path) -> Result<(), String> {
    let pointer_path = bootstrap_pointer_path();
    if let Some(parent) = pointer_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create bootstrap dir {}: {e}", parent.display()))?;
    }
    let ptr = BootstrapPointer {
        root_path: root_path.to_string_lossy().to_string(),
    };
    let json = serde_json::to_string_pretty(&ptr)
        .map_err(|e| format!("Failed to serialize bootstrap pointer: {e}"))?;
    atomic_write_file(&pointer_path, json.as_bytes())
}

/// Validates a user-supplied filesystem path string (rejects empty, null bytes, or control chars).
pub fn validate_path_input(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Path contains invalid control characters.".to_string());
    }
    Ok(PathBuf::from(trimmed))
}

/// Validates a TCP port number (must be >= 1 and <= 65535).
pub fn validate_port(port: u16, label: &str) -> Result<u16, String> {
    if port == 0 {
        return Err(format!("{label} port cannot be 0."));
    }
    Ok(port)
}

/// Validates an optional HTTPS/HTTP manifest URL.
pub fn validate_manifest_url(url: &Option<String>) -> Result<Option<String>, String> {
    match url {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
                return Err("Manifest URL must start with https:// or http://.".to_string());
            }
            if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err("Manifest URL contains whitespace or control characters.".to_string());
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Ensures the full portable directory layout exists inside `root`.
pub fn ensure_directory_layout(root: &Path) -> Result<DirectoryLayoutStatus, String> {
    let bin_apache = root.join("bin").join("apache");
    let bin_mysql = root.join("bin").join("mysql");
    let bin_nginx = root.join("bin").join("nginx");
    let bin_php = root.join("bin").join("php");
    let active_php_junction = root.join("bin").join("active-php");
    let data_dir = root.join("data");
    let sites_enabled = root.join("etc").join("apache2").join("sites-enabled");
    let mod_php_conf = root.join("etc").join("apache2").join("mod_php.conf");
    let ssl_dir = root.join("etc").join("ssl");
    let tmp_dir = root.join("tmp");
    let www_dir = root.join("www");

    let required_dirs = [
        root.to_path_buf(),
        bin_apache.clone(),
        bin_mysql.clone(),
        bin_nginx.clone(),
        bin_php.clone(),
        data_dir.clone(),
        sites_enabled.clone(),
        ssl_dir.clone(),
        tmp_dir.clone(),
        www_dir.clone(),
    ];

    for dir in &required_dirs {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
    }

    // Ensure mod_php.conf exists as a valid empty/placeholder Apache include so httpd -t never fails on missing file.
    if !mod_php_conf.exists() {
        atomic_write_file(
            &mod_php_conf,
            b"# Auto-generated by Brixel. Select a PHP version in PHP Manager to populate.\n",
        )?;
    }

    // Create a helpful default welcome index.php in www/ if www/ is completely empty.
    let index_php = www_dir.join("index.php");
    if is_dir_empty(&www_dir) && !index_php.exists() {
        let starter = r#"<?php
declare(strict_types=1);
?><!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>Brixel Local Stack</title></head>
<body style="font-family: system-ui, sans-serif; padding: 2rem; background: #0f172a; color: #e2e8f0;">
  <h1>Brixel Local Web Stack</h1>
  <p>Running PHP <?= htmlspecialchars(PHP_VERSION, ENT_QUOTES, 'UTF-8') ?> on <?= htmlspecialchars($_SERVER['SERVER_SOFTWARE'] ?? 'Apache', ENT_QUOTES, 'UTF-8') ?>.</p>
</body>
</html>
"#;
        let _ = atomic_write_file(&index_php, starter.as_bytes());
    }

    Ok(DirectoryLayoutStatus {
        root_path: root.to_string_lossy().to_string(),
        bin_apache: bin_apache.to_string_lossy().to_string(),
        bin_mysql: bin_mysql.to_string_lossy().to_string(),
        bin_nginx: bin_nginx.to_string_lossy().to_string(),
        bin_php: bin_php.to_string_lossy().to_string(),
        active_php_junction: active_php_junction.to_string_lossy().to_string(),
        data_dir: data_dir.to_string_lossy().to_string(),
        sites_enabled: sites_enabled.to_string_lossy().to_string(),
        mod_php_conf: mod_php_conf.to_string_lossy().to_string(),
        ssl_dir: ssl_dir.to_string_lossy().to_string(),
        tmp_dir: tmp_dir.to_string_lossy().to_string(),
        www_dir: www_dir.to_string_lossy().to_string(),
        effective_projects_dir: www_dir.to_string_lossy().to_string(),
    })
}

fn is_dir_empty(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(false)
}

/// Loads `brixel.config.json` from `root`, creating default config + folders if absent.
pub fn load_or_init_config(root: &Path) -> Result<BrixelConfig, String> {
    ensure_directory_layout(root)?;
    let config_path = root.join(CONFIG_FILE_NAME);
    if config_path.exists() {
        let raw = fs::read_to_string(&config_path)
            .map_err(|e| format!("Failed to read {}: {e}", config_path.display()))?;
        let mut cfg: BrixelConfig = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid JSON in {}: {e}", config_path.display()))?;
        if cfg.root_path.trim().is_empty() {
            cfg.root_path = root.to_string_lossy().to_string();
        }
        Ok(cfg)
    } else {
        let cfg = BrixelConfig {
            root_path: root.to_string_lossy().to_string(),
            ..BrixelConfig::default()
        };
        save_config_to_root(root, &cfg)?;
        Ok(cfg)
    }
}

/// Validates and atomically writes `brixel.config.json` into `root`.
pub fn save_config_to_root(root: &Path, cfg: &BrixelConfig) -> Result<(), String> {
    validate_port(cfg.apache_port, "Apache HTTP")?;
    validate_port(cfg.apache_ssl_port, "Apache HTTPS")?;
    validate_port(cfg.mysql_port, "MySQL")?;
    validate_manifest_url(&cfg.manifest_url)?;
    if cfg.apache_port == cfg.apache_ssl_port || cfg.apache_port == cfg.mysql_port || cfg.apache_ssl_port == cfg.mysql_port {
        return Err("Apache HTTP, HTTPS, and MySQL ports must all be distinct.".to_string());
    }

    ensure_directory_layout(root)?;
    let config_path = root.join(CONFIG_FILE_NAME);
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    atomic_write_file(&config_path, json.as_bytes())
}

/// Resolves the effective projects directory (`projects_dir` if set and valid, else `<root>/www`).
pub fn effective_projects_dir(cfg: &BrixelConfig) -> PathBuf {
    if let Some(ref dir) = cfg.projects_dir {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from(&cfg.root_path).join("www")
}

/// Atomically writes `contents` to `target` using a sibling temporary file and rename.
pub fn atomic_write_file(target: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Invalid target path without parent: {}", target.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create parent directory {}: {e}", parent.display()))?;

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("Invalid target filename: {}", target.display()))?;
    let tmp_path = parent.join(format!(".{file_name}.brixel.tmp"));

    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp file {}: {e}", tmp_path.display()))?;
        file.write_all(contents)
            .map_err(|e| format!("Failed to write temp file {}: {e}", tmp_path.display()))?;
        file.sync_all()
            .map_err(|e| format!("Failed to flush temp file {}: {e}", tmp_path.display()))?;
    }

    if target.exists() {
        // On Windows, std::fs::rename replaces existing files in modern Rust std,
        // but removing read-only or falling back ensures reliability.
        if let Err(err) = fs::rename(&tmp_path, target) {
            let _ = fs::remove_file(target);
            fs::rename(&tmp_path, target).map_err(|e2| {
                let _ = fs::remove_file(&tmp_path);
                format!(
                    "Failed to replace {}: {err} / {e2}",
                    target.display()
                )
            })?;
        }
    } else {
        fs::rename(&tmp_path, target).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Failed to rename temp file to {}: {e}", target.display())
        })?;
    }
    Ok(())
}

/// Formats a Windows path with forward slashes for Apache `.conf` directives.
pub fn to_apache_slash_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    // Strip Windows extended-length prefix if canonicalized.
    raw.strip_prefix("//?/").unwrap_or(&raw).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_portable_directory_layout_and_config() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("Brixel");
        let cfg = load_or_init_config(&root).expect("init config");
        assert_eq!(cfg.apache_port, 80);
        assert_eq!(cfg.mysql_port, 3306);
        assert!(root.join("bin").join("apache").is_dir());
        assert!(root.join("bin").join("mysql").is_dir());
        assert!(root.join("bin").join("nginx").is_dir());
        assert!(root.join("bin").join("php").is_dir());
        assert!(root.join("data").is_dir());
        assert!(root.join("etc").join("apache2").join("sites-enabled").is_dir());
        assert!(root.join("etc").join("apache2").join("mod_php.conf").is_file());
        assert!(root.join("etc").join("ssl").is_dir());
        assert!(root.join("tmp").is_dir());
        assert!(root.join("www").is_dir());
        assert!(root.join("brixel.config.json").is_file());
    }

    #[test]
    fn rejects_invalid_ports_and_urls() {
        assert!(validate_port(0, "Apache").is_err());
        assert!(validate_port(8080, "Apache").is_ok());
        assert!(validate_manifest_url(&Some("ftp://bad.example.com".into())).is_err());
        assert!(validate_manifest_url(&Some("https://example.com/manifest.json".into())).is_ok());
    }
}


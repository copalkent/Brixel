use crate::config::{atomic_write_file, to_apache_slash_path, BrixelConfig};
use crate::junction::{get_junction_target, set_directory_junction};
use crate::process::{
    apache_httpd_exe, find_apache_installation, generate_brixel_httpd_conf, test_apache_config,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpInstallation {
    pub folder_name: String,
    pub path: String,
    pub version: String,
    pub branch: String,
    pub vs_build: Option<String>,
    pub arch: Option<String>,
    pub has_php_exe: bool,
    pub has_apache_dll: bool,
    pub is_active: bool,
    pub is_cli_active: bool,
    pub compatible_with_apache: bool,
    pub compatibility_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryInstallation {
    pub folder_name: String,
    pub path: String,
    pub version: String,
    pub vs_build: Option<String>,
    pub arch: Option<String>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledVersionsInventory {
    pub php: Vec<PhpInstallation>,
    pub apache: Vec<BinaryInstallation>,
    pub mysql: Vec<BinaryInstallation>,
    pub cli_junction_target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpInfoEntry {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpInfoSection {
    pub section: String,
    pub entries: Vec<PhpInfoEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpInfoResult {
    pub version: String,
    pub php_path: String,
    pub modules: Vec<String>,
    pub sections: Vec<PhpInfoSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpIniSettings {
    pub ini_path: String,
    pub memory_limit: String,
    pub upload_max_filesize: String,
    pub post_max_size: String,
    pub max_execution_time: String,
    pub display_errors: String,
    pub date_timezone: String,
    pub session_upload_progress_enabled: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpExtension {
    pub name: String,
    pub dll_name: String,
    pub enabled: bool,
}

/// Extracts semantic version (`8.3.36`), VS runtime (`vs16`/`vs17`), and arch (`x64`/`x86`) from a folder name.
pub fn parse_binary_metadata(folder_name: &str) -> (String, Option<String>, Option<String>) {
    let lower = folder_name.to_lowercase();
    let ver_re = Regex::new(r"(\d+\.\d+\.\d+)").unwrap();
    let version = ver_re
        .captures(&lower)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| folder_name.to_string());

    let vs_re = Regex::new(r"(vs\d+|vc\d+)").unwrap();
    let vs_build = vs_re
        .captures(&lower)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string());

    let arch = if lower.contains("x64") || lower.contains("win64") || lower.contains("winx64") {
        Some("x64".to_string())
    } else if lower.contains("x86") || lower.contains("win32") {
        // Note: Windows PHP zip names use Win32-vs16-x64, so check x64 first!
        Some("x86".to_string())
    } else {
        None
    };

    (version, vs_build, arch)
}

pub fn branch_from_version(version: &str) -> String {
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some(maj), Some(min)) => format!("{maj}.{min}"),
        _ => version.to_string(),
    }
}

/// Checks whether a PHP installation's Thread Safe DLL and VS runtime/arch match Apache.
pub fn check_apache_php_compatibility(
    php_dir: &Path,
    php_vs: Option<&str>,
    php_arch: Option<&str>,
    apache_vs: Option<&str>,
    apache_arch: Option<&str>,
) -> (bool, Option<String>) {
    let dll = php_dir.join("php8apache2_4.dll");
    if !dll.is_file() {
        return (
            false,
            Some("Missing php8apache2_4.dll (Non-Thread-Safe build cannot run as Apache module).".to_string()),
        );
    }

    if let (Some(pa), Some(aa)) = (php_arch, apache_arch) {
        if !pa.eq_ignore_ascii_case(aa) {
            return (
                false,
                Some(format!(
                    "Architecture mismatch: PHP is {pa} but Apache is {aa}."
                )),
            );
        }
    }

    if let (Some(pv), Some(av)) = (php_vs, apache_vs) {
        let p_norm = pv.to_lowercase();
        let a_norm = av.to_lowercase();
        // VS16 and VS17 share the vc14x binary ABI, while older VC11/VC14/VC15 can conflict.
        let compatible_pair = p_norm == a_norm
            || ((p_norm == "vs16" || p_norm == "vs17") && (a_norm == "vs16" || a_norm == "vs17"));
        if !compatible_pair {
            return (
                false,
                Some(format!(
                    "Visual Studio runtime mismatch: PHP uses {pv} while Apache uses {av}."
                )),
            );
        }
    }

    (true, None)
}

/// Scans `bin/php`, `bin/apache`, and `bin/mysql` to return installed versions.
pub fn scan_installed_versions(cfg: &BrixelConfig) -> InstalledVersionsInventory {
    let root = Path::new(&cfg.root_path);
    let junction_path = root.join("bin").join("active-php");
    let junction_target = get_junction_target(&junction_path);
    let junction_target_str = junction_target
        .as_ref()
        .map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string());

    // Scan Apache first so we know active Apache VS/arch for PHP compatibility checks.
    let mut apache_list = Vec::new();
    let apache_base = root.join("bin").join("apache");
    if let Ok(entries) = fs::read_dir(&apache_base) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && apache_httpd_exe(&p).is_some() {
                let folder = entry.file_name().to_string_lossy().to_string();
                let (version, vs_build, arch) = parse_binary_metadata(&folder);
                let is_active = cfg.active_apache_version.as_deref() == Some(folder.as_str());
                apache_list.push(BinaryInstallation {
                    folder_name: folder,
                    path: p.to_string_lossy().to_string(),
                    version,
                    vs_build,
                    arch,
                    is_active,
                });
            }
        }
    }
    apache_list.sort_by(|a, b| b.folder_name.cmp(&a.folder_name));
    if apache_list.iter().all(|a| !a.is_active) {
        if let Some(first) = apache_list.first_mut() {
            first.is_active = true;
        }
    }

    let active_apache_meta = apache_list
        .iter()
        .find(|a| a.is_active)
        .map(|a| (a.vs_build.clone(), a.arch.clone()));

    // Scan MySQL
    let mut mysql_list = Vec::new();
    let mysql_base = root.join("bin").join("mysql");
    if let Ok(entries) = fs::read_dir(&mysql_base) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && crate::process::mysql_mysqld_exe(&p).is_some() {
                let folder = entry.file_name().to_string_lossy().to_string();
                let (version, vs_build, arch) = parse_binary_metadata(&folder);
                let is_active = cfg.active_mysql_version.as_deref() == Some(folder.as_str());
                mysql_list.push(BinaryInstallation {
                    folder_name: folder,
                    path: p.to_string_lossy().to_string(),
                    version,
                    vs_build,
                    arch,
                    is_active,
                });
            }
        }
    }
    mysql_list.sort_by(|a, b| b.folder_name.cmp(&a.folder_name));
    if mysql_list.iter().all(|m| !m.is_active) {
        if let Some(first) = mysql_list.first_mut() {
            first.is_active = true;
        }
    }

    // Scan PHP
    let mut php_list = Vec::new();
    let php_base = root.join("bin").join("php");
    if let Ok(entries) = fs::read_dir(&php_base) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let folder = entry.file_name().to_string_lossy().to_string();
            let has_php_exe = p.join("php.exe").is_file();
            if !has_php_exe {
                continue;
            }
            let has_apache_dll = p.join("php8apache2_4.dll").is_file();
            let (mut version, vs_build, arch) = parse_binary_metadata(&folder);
            if let Some(detected) = query_php_short_version(&p.join("php.exe")) {
                version = detected;
            }
            let branch = branch_from_version(&version);
            let is_active = cfg.active_php_version.as_deref() == Some(folder.as_str());
            let is_cli_active = junction_target_str
                .as_ref()
                .map(|jt| Path::new(jt).file_name() == Some(std::ffi::OsStr::new(&folder)))
                .unwrap_or(false);

            let (compatible_with_apache, compatibility_note) = match &active_apache_meta {
                Some((av, aa)) => check_apache_php_compatibility(
                    &p,
                    vs_build.as_deref(),
                    arch.as_deref(),
                    av.as_deref(),
                    aa.as_deref(),
                ),
                None => check_apache_php_compatibility(
                    &p,
                    vs_build.as_deref(),
                    arch.as_deref(),
                    None,
                    None,
                ),
            };

            php_list.push(PhpInstallation {
                folder_name: folder,
                path: p.to_string_lossy().to_string(),
                version,
                branch,
                vs_build,
                arch,
                has_php_exe,
                has_apache_dll,
                is_active,
                is_cli_active,
                compatible_with_apache,
                compatibility_note,
            });
        }
    }
    php_list.sort_by(|a, b| b.version.cmp(&a.version));

    InstalledVersionsInventory {
        php: php_list,
        apache: apache_list,
        mysql: mysql_list,
        cli_junction_target: junction_target_str,
    }
}

fn query_php_short_version(php_exe: &Path) -> Option<String> {
    let mut cmd = Command::new(php_exe);
    cmd.arg("-r").arg("echo PHP_VERSION;");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if out.status.success() {
        let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !ver.is_empty() {
            return Some(ver);
        }
    }
    None
}

/// Ensures `php.ini` exists inside `php_dir` (initializing from `php.ini-development` if needed).
pub fn ensure_php_ini(php_dir: &Path) -> Result<PathBuf, String> {
    let ini_path = php_dir.join("php.ini");
    if ini_path.is_file() {
        return Ok(ini_path);
    }
    let dev_ini = php_dir.join("php.ini-development");
    let prod_ini = php_dir.join("php.ini-production");
    let source = if dev_ini.is_file() {
        dev_ini
    } else if prod_ini.is_file() {
        prod_ini
    } else {
        let minimal = format!(
            "[PHP]\nextension_dir = \"{}\"\nmemory_limit = 256M\nupload_max_filesize = 64M\npost_max_size = 64M\nmax_execution_time = 60\ndisplay_errors = On\ndate.timezone = UTC\nsession.upload_progress.enabled = 0\n",
            to_apache_slash_path(&php_dir.join("ext"))
        );
        atomic_write_file(&ini_path, minimal.as_bytes())?;
        return Ok(ini_path);
    };

    let raw = fs::read_to_string(&source)
        .map_err(|e| format!("Failed to read {}: {e}", source.display()))?;
    let ext_dir = to_apache_slash_path(&php_dir.join("ext"));
    let mut updated = set_ini_directive_in_text(&raw, "extension_dir", &format!("\"{ext_dir}\""));
    // Harden session.upload_progress by default to mitigate PHP2Shell / session upload progress attacks
    updated = set_ini_directive_in_text(&updated, "session.upload_progress.enabled", "0");
    atomic_write_file(&ini_path, updated.as_bytes())?;
    Ok(ini_path)
}

/// Generates `etc/apache2/mod_php.conf`, validates `php8apache2_4.dll` and VS runtime/arch,
/// tests `httpd.exe -t`, and updates `bin/active-php` junction.
pub fn switch_php_version(cfg: &mut BrixelConfig, folder_name: &str) -> Result<String, String> {
    if folder_name.trim().is_empty()
        || folder_name.contains("..")
        || folder_name.contains('/')
        || folder_name.contains('\\')
    {
        return Err("Invalid PHP folder name.".to_string());
    }

    let root = Path::new(&cfg.root_path);
    let php_dir = root.join("bin").join("php").join(folder_name);
    if !php_dir.is_dir() || !php_dir.join("php.exe").is_file() {
        return Err(format!(
            "PHP directory {} is missing or does not contain php.exe.",
            php_dir.display()
        ));
    }

    let (_, php_vs, php_arch) = parse_binary_metadata(folder_name);
    let apache_info = find_apache_installation(root, cfg.active_apache_version.as_deref()).ok();
    let (apache_vs, apache_arch) = apache_info
        .as_ref()
        .map(|(ver, _)| {
            let (_, vs, arch) = parse_binary_metadata(ver);
            (vs, arch)
        })
        .unwrap_or((None, None));

    let (compatible, compat_note) = check_apache_php_compatibility(
        &php_dir,
        php_vs.as_deref(),
        php_arch.as_deref(),
        apache_vs.as_deref(),
        apache_arch.as_deref(),
    );
    if !compatible {
        return Err(compat_note.unwrap_or_else(|| "Incompatible PHP build for Apache.".to_string()));
    }

    ensure_php_ini(&php_dir)?;

    let mod_php_path = root.join("etc").join("apache2").join("mod_php.conf");
    let prev_mod_php = fs::read_to_string(&mod_php_path).ok();

    let php_slash = to_apache_slash_path(&php_dir);
    let mod_php_content = format!(
        "# Auto-generated by Brixel\nLoadModule php_module \"{php_slash}/php8apache2_4.dll\"\nPHPIniDir \"{php_slash}\"\nAddType application/x-httpd-php .php\n"
    );
    atomic_write_file(&mod_php_path, mod_php_content.as_bytes())?;

    // Validate Apache config before committing if Apache is installed
    if let Some((_, apache_dir)) = apache_info {
        if let Some(httpd_exe) = apache_httpd_exe(&apache_dir) {
            let conf_path = generate_brixel_httpd_conf(cfg, &apache_dir)?;
            if let Err(err) = test_apache_config(&httpd_exe, &conf_path) {
                if let Some(prev) = prev_mod_php {
                    let _ = atomic_write_file(&mod_php_path, prev.as_bytes());
                }
                return Err(format!(
                    "Apache configuration check (httpd.exe -t) failed after switching PHP; reverted mod_php.conf:\n{err}"
                ));
            }
        }
    }

    // Update CLI junction bin/active-php
    let junction_path = root.join("bin").join("active-php");
    set_directory_junction(&junction_path, &php_dir)?;

    cfg.active_php_version = Some(folder_name.to_string());
    Ok(format!("Switched Apache and CLI PHP to {folder_name}."))
}

/// Resolves the active PHP directory (from config or `bin/active-php` junction).
pub fn resolve_active_php_dir(cfg: &BrixelConfig) -> Result<PathBuf, String> {
    let root = Path::new(&cfg.root_path);
    if let Some(ref active) = cfg.active_php_version {
        let dir = root.join("bin").join("php").join(active);
        if dir.is_dir() && dir.join("php.exe").is_file() {
            return Ok(dir);
        }
    }
    let junction = root.join("bin").join("active-php");
    if let Some(target) = get_junction_target(&junction) {
        if target.join("php.exe").is_file() {
            return Ok(target);
        }
    }
    Err("No active PHP version is selected or installed in bin/php/.".to_string())
}

/// Runs `php -i` and `php -m` from the active PHP binary and parses the output.
pub fn fetch_php_info(cfg: &BrixelConfig) -> Result<PhpInfoResult, String> {
    let php_dir = resolve_active_php_dir(cfg)?;
    let php_exe = php_dir.join("php.exe");

    let mut cmd_i = Command::new(&php_exe);
    cmd_i.arg("-i");
    #[cfg(windows)]
    cmd_i.creation_flags(CREATE_NO_WINDOW);
    let out_i = cmd_i
        .output()
        .map_err(|e| format!("Failed to run php -i: {e}"))?;
    if !out_i.status.success() {
        return Err(format!(
            "php -i failed: {}",
            String::from_utf8_lossy(&out_i.stderr)
        ));
    }

    let mut cmd_m = Command::new(&php_exe);
    cmd_m.arg("-m");
    #[cfg(windows)]
    cmd_m.creation_flags(CREATE_NO_WINDOW);
    let out_m = cmd_m
        .output()
        .map_err(|e| format!("Failed to run php -m: {e}"))?;
    let modules = String::from_utf8_lossy(&out_m.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('[') && !l.ends_with(']'))
        .collect::<Vec<_>>();

    let raw_info = String::from_utf8_lossy(&out_i.stdout);
    let sections = parse_php_info_output(&raw_info);
    let version = query_php_short_version(&php_exe).unwrap_or_else(|| "Unknown".to_string());

    Ok(PhpInfoResult {
        version,
        php_path: php_dir.to_string_lossy().to_string(),
        modules,
        sections,
    })
}

fn parse_php_info_output(raw: &str) -> Vec<PhpInfoSection> {
    let mut sections: Vec<PhpInfoSection> = Vec::new();
    let mut current_name = "General".to_string();
    let mut current_entries: Vec<PhpInfoEntry> = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once("=>") {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if !key.is_empty() {
                current_entries.push(PhpInfoEntry { key, value: val });
            }
        } else if !trimmed.starts_with("____") && !trimmed.contains("=>") && trimmed.len() < 64 {
            if !current_entries.is_empty() {
                sections.push(PhpInfoSection {
                    section: current_name,
                    entries: std::mem::take(&mut current_entries),
                });
            }
            current_name = trimmed.to_string();
        }
    }
    if !current_entries.is_empty() {
        sections.push(PhpInfoSection {
            section: current_name,
            entries: current_entries,
        });
    }
    sections
}

/// Reads common `php.ini` directives for the active PHP version.
pub fn read_php_ini_settings(cfg: &BrixelConfig) -> Result<PhpIniSettings, String> {
    let php_dir = resolve_active_php_dir(cfg)?;
    let ini_path = ensure_php_ini(&php_dir)?;
    let raw = fs::read_to_string(&ini_path)
        .map_err(|e| format!("Failed to read {}: {e}", ini_path.display()))?;

    Ok(PhpIniSettings {
        ini_path: ini_path.to_string_lossy().to_string(),
        memory_limit: get_ini_directive(&raw, "memory_limit").unwrap_or_else(|| "128M".into()),
        upload_max_filesize: get_ini_directive(&raw, "upload_max_filesize")
            .unwrap_or_else(|| "2M".into()),
        post_max_size: get_ini_directive(&raw, "post_max_size").unwrap_or_else(|| "8M".into()),
        max_execution_time: get_ini_directive(&raw, "max_execution_time")
            .unwrap_or_else(|| "30".into()),
        display_errors: get_ini_directive(&raw, "display_errors").unwrap_or_else(|| "Off".into()),
        date_timezone: get_ini_directive(&raw, "date.timezone").unwrap_or_else(|| "UTC".into()),
        session_upload_progress_enabled: get_ini_directive(&raw, "session.upload_progress.enabled")
            .unwrap_or_else(|| "0".into()),
    })
}

/// Validates and atomically updates common `php.ini` directives, always creating `php.ini.bak` first.
pub fn update_php_ini_settings(
    cfg: &BrixelConfig,
    settings: &PhpIniSettings,
) -> Result<PhpIniSettings, String> {
    validate_ini_size_or_int(&settings.memory_limit, "memory_limit", true)?;
    validate_ini_size_or_int(&settings.upload_max_filesize, "upload_max_filesize", false)?;
    validate_ini_size_or_int(&settings.post_max_size, "post_max_size", false)?;
    validate_ini_int(&settings.max_execution_time, "max_execution_time")?;
    validate_ini_bool_str(&settings.display_errors, "display_errors")?;
    validate_ini_timezone(&settings.date_timezone)?;
    validate_ini_bool_str(
        &settings.session_upload_progress_enabled,
        "session.upload_progress.enabled",
    )?;

    let php_dir = resolve_active_php_dir(cfg)?;
    let ini_path = ensure_php_ini(&php_dir)?;
    let raw = fs::read_to_string(&ini_path)
        .map_err(|e| format!("Failed to read {}: {e}", ini_path.display()))?;

    write_ini_backup(&ini_path, &raw)?;

    let mut updated = set_ini_directive_in_text(&raw, "memory_limit", settings.memory_limit.trim());
    updated = set_ini_directive_in_text(
        &updated,
        "upload_max_filesize",
        settings.upload_max_filesize.trim(),
    );
    updated = set_ini_directive_in_text(&updated, "post_max_size", settings.post_max_size.trim());
    updated = set_ini_directive_in_text(
        &updated,
        "max_execution_time",
        settings.max_execution_time.trim(),
    );
    updated = set_ini_directive_in_text(&updated, "display_errors", settings.display_errors.trim());
    updated = set_ini_directive_in_text(&updated, "date.timezone", settings.date_timezone.trim());
    updated = set_ini_directive_in_text(
        &updated,
        "session.upload_progress.enabled",
        settings.session_upload_progress_enabled.trim(),
    );

    atomic_write_file(&ini_path, updated.as_bytes())?;
    read_php_ini_settings(cfg)
}

/// Scans `ext/*.dll` in the active PHP folder and matches each against `php.ini`.
pub fn list_php_extensions(cfg: &BrixelConfig) -> Result<Vec<PhpExtension>, String> {
    let php_dir = resolve_active_php_dir(cfg)?;
    let ini_path = ensure_php_ini(&php_dir)?;
    let raw = fs::read_to_string(&ini_path)
        .map_err(|e| format!("Failed to read {}: {e}", ini_path.display()))?;
    let enabled_set = parse_enabled_extensions(&raw);

    let ext_dir = php_dir.join("ext");
    if !ext_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut extensions = Vec::new();
    let entries = fs::read_dir(&ext_dir)
        .map_err(|e| format!("Failed to read {}: {e}", ext_dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("dll")) != Some(true) {
            continue;
        }
        let dll_name = entry.file_name().to_string_lossy().to_string();
        let short_name = normalize_extension_name(&dll_name);
        let enabled = enabled_set.contains(&short_name.to_lowercase())
            || enabled_set.contains(&dll_name.to_lowercase());
        extensions.push(PhpExtension {
            name: short_name,
            dll_name,
            enabled,
        });
    }
    extensions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(extensions)
}

/// Enables or disables a PHP extension in `php.ini` after creating `php.ini.bak`.
pub fn toggle_php_extension(
    cfg: &BrixelConfig,
    extension_name: &str,
    enable: bool,
) -> Result<Vec<PhpExtension>, String> {
    let clean = normalize_extension_name(extension_name);
    if clean.is_empty()
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("Invalid extension name.".to_string());
    }

    let php_dir = resolve_active_php_dir(cfg)?;
    let ini_path = ensure_php_ini(&php_dir)?;
    let raw = fs::read_to_string(&ini_path)
        .map_err(|e| format!("Failed to read {}: {e}", ini_path.display()))?;
    write_ini_backup(&ini_path, &raw)?;

    let updated = set_extension_in_ini_text(&raw, &clean, enable);
    atomic_write_file(&ini_path, updated.as_bytes())?;
    list_php_extensions(cfg)
}

fn write_ini_backup(ini_path: &Path, contents: &str) -> Result<(), String> {
    let bak_path = ini_path.with_extension("ini.bak");
    atomic_write_file(&bak_path, contents.as_bytes())
}

pub fn normalize_extension_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let no_ext = trimmed
        .strip_suffix(".dll")
        .or_else(|| trimmed.strip_suffix(".DLL"))
        .unwrap_or(trimmed);
    no_ext
        .strip_prefix("php_")
        .or_else(|| no_ext.strip_prefix("PHP_"))
        .unwrap_or(no_ext)
        .to_string()
}

pub fn parse_enabled_extensions(ini_text: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    for line in ini_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim().eq_ignore_ascii_case("extension") {
                let clean_val = val
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'');
                if !clean_val.is_empty() {
                    set.insert(normalize_extension_name(clean_val).to_lowercase());
                    set.insert(clean_val.to_lowercase());
                }
            }
        }
    }
    set
}

pub fn set_extension_in_ini_text(ini_text: &str, ext_name: &str, enable: bool) -> String {
    let target_short = normalize_extension_name(ext_name).to_lowercase();
    let target_dll = format!("php_{target_short}.dll");
    let mut found = false;
    let mut out_lines = Vec::new();

    for line in ini_text.lines() {
        let trimmed = line.trim();
        let uncommented = trimmed.trim_start_matches(';').trim();
        let mut handled = false;
        if let Some((key, val)) = uncommented.split_once('=') {
            if key.trim().eq_ignore_ascii_case("extension") {
                let val_clean = val
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_lowercase();
                if val_clean == target_short || val_clean == target_dll {
                    found = true;
                    handled = true;
                    if enable {
                        out_lines.push(format!("extension={target_short}"));
                    } else {
                        out_lines.push(format!(";extension={target_short}"));
                    }
                }
            }
        }
        if !handled {
            out_lines.push(line.to_string());
        }
    }

    if !found && enable {
        out_lines.push(format!("extension={target_short}"));
    }

    let mut result = out_lines.join("\n");
    if ini_text.ends_with('\n') || !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

pub fn get_ini_directive(ini_text: &str, key_name: &str) -> Option<String> {
    let mut last_value = None;
    for line in ini_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key_name) {
                let val = v
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string();
                last_value = Some(val);
            }
        }
    }
    last_value
}

pub fn set_ini_directive_in_text(ini_text: &str, key_name: &str, value: &str) -> String {
    let mut replaced = false;
    let mut out_lines = Vec::new();
    for line in ini_text.lines() {
        let trimmed = line.trim();
        let uncommented = trimmed.trim_start_matches(';').trim();
        let mut matched = false;
        if let Some((k, _)) = uncommented.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key_name) {
                if !replaced {
                    out_lines.push(format!("{key_name} = {value}"));
                    replaced = true;
                    matched = true;
                } else if !trimmed.starts_with(';') {
                    // Comment out duplicate active declarations
                    out_lines.push(format!(";{trimmed}"));
                    matched = true;
                }
            }
        }
        if !matched {
            out_lines.push(line.to_string());
        }
    }

    if !replaced {
        out_lines.push(format!("{key_name} = {value}"));
    }

    let mut result = out_lines.join("\n");
    result.push('\n');
    result
}

/// Migrates compatible non-path settings and matching extensions from `old_ini` into `new_php_dir/php.ini`.
pub fn migrate_php_ini_settings(old_ini_path: &Path, new_php_dir: &Path) -> Result<Vec<String>, String> {
    let new_ini_path = ensure_php_ini(new_php_dir)?;
    let old_raw = fs::read_to_string(old_ini_path)
        .map_err(|e| format!("Failed to read old php.ini {}: {e}", old_ini_path.display()))?;
    let mut new_raw = fs::read_to_string(&new_ini_path)
        .map_err(|e| format!("Failed to read new php.ini {}: {e}", new_ini_path.display()))?;

    let directives_to_copy = [
        "memory_limit",
        "upload_max_filesize",
        "post_max_size",
        "max_execution_time",
        "display_errors",
        "date.timezone",
        "session.upload_progress.enabled",
    ];
    for key in directives_to_copy {
        if let Some(val) = get_ini_directive(&old_raw, key) {
            new_raw = set_ini_directive_in_text(&new_raw, key, &val);
        }
    }

    // Ensure extension_dir always points to the NEW PHP folder's ext/
    let new_ext_dir = new_php_dir.join("ext");
    new_raw = set_ini_directive_in_text(
        &new_raw,
        "extension_dir",
        &format!("\"{}\"", to_apache_slash_path(&new_ext_dir)),
    );

    // Copy enabled extensions only if matching DLL exists in new_php_dir/ext/
    let old_enabled = parse_enabled_extensions(&old_raw);
    let mut migrated_exts = Vec::new();
    if new_ext_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&new_ext_dir) {
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if !fname.to_lowercase().ends_with(".dll") {
                    continue;
                }
                let short = normalize_extension_name(&fname).to_lowercase();
                if old_enabled.contains(&short) || old_enabled.contains(&fname.to_lowercase()) {
                    new_raw = set_extension_in_ini_text(&new_raw, &short, true);
                    migrated_exts.push(short);
                }
            }
        }
    }

    write_ini_backup(&new_ini_path, &new_raw)?;
    atomic_write_file(&new_ini_path, new_raw.as_bytes())?;
    Ok(migrated_exts)
}

fn validate_ini_size_or_int(val: &str, label: &str, allow_negative_one: bool) -> Result<(), String> {
    let t = val.trim();
    if allow_negative_one && t == "-1" {
        return Ok(());
    }
    let re = Regex::new(r"^\d+[KMGkmg]?$").unwrap();
    if !re.is_match(t) {
        return Err(format!("{label} must be a valid size (e.g. 256M, 64M, 1G) or integer."));
    }
    Ok(())
}

fn validate_ini_int(val: &str, label: &str) -> Result<(), String> {
    val.trim()
        .parse::<u32>()
        .map(|_| ())
        .map_err(|_| format!("{label} must be a non-negative integer."))
}

fn validate_ini_bool_str(val: &str, label: &str) -> Result<(), String> {
    let lower = val.trim().to_lowercase();
    if matches!(lower.as_str(), "on" | "off" | "1" | "0" | "true" | "false") {
        Ok(())
    } else {
        Err(format!("{label} must be On, Off, 1, or 0."))
    }
}

fn validate_ini_timezone(val: &str) -> Result<(), String> {
    let t = val.trim();
    if t.is_empty()
        || !t
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
    {
        return Err("date.timezone contains invalid characters (e.g., use UTC or Asia/Manila).".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_and_updates_php_ini_directives_and_extensions() {
        let sample = "[PHP]\nmemory_limit = 128M\n;extension=mysqli\nextension=curl\ndate.timezone = UTC\n";
        assert_eq!(get_ini_directive(sample, "memory_limit").as_deref(), Some("128M"));

        let updated = set_ini_directive_in_text(sample, "memory_limit", "512M");
        assert_eq!(get_ini_directive(&updated, "memory_limit").as_deref(), Some("512M"));

        let enabled = set_extension_in_ini_text(&updated, "mysqli", true);
        let active = parse_enabled_extensions(&enabled);
        assert!(active.contains("mysqli"));
        assert!(active.contains("curl"));

        let disabled = set_extension_in_ini_text(&enabled, "curl", false);
        let active2 = parse_enabled_extensions(&disabled);
        assert!(!active2.contains("curl"));
        assert!(active2.contains("mysqli"));
    }

    #[test]
    fn migrates_settings_to_new_php_dir_safely() {
        let dir = tempdir().unwrap();
        let old_ini = dir.path().join("old.ini");
        fs::write(
            &old_ini,
            "[PHP]\nmemory_limit = 512M\nupload_max_filesize = 128M\ndate.timezone = Asia/Manila\nextension=mysqli\nextension=missing_ext\n",
        )
        .unwrap();

        let new_php = dir.path().join("php-8.4.27-Win32-vs17-x64");
        fs::create_dir_all(new_php.join("ext")).unwrap();
        fs::write(new_php.join("ext").join("php_mysqli.dll"), b"dll").unwrap();

        let migrated = migrate_php_ini_settings(&old_ini, &new_php).unwrap();
        assert_eq!(migrated, vec!["mysqli".to_string()]);

        let new_ini = fs::read_to_string(new_php.join("php.ini")).unwrap();
        assert_eq!(get_ini_directive(&new_ini, "memory_limit").as_deref(), Some("512M"));
        assert_eq!(
            get_ini_directive(&new_ini, "date.timezone").as_deref(),
            Some("Asia/Manila")
        );
        assert!(parse_enabled_extensions(&new_ini).contains("mysqli"));
        assert!(!parse_enabled_extensions(&new_ini).contains("missing_ext"));
    }
}


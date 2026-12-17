use crate::config::{validate_manifest_url, BrixelConfig};
use crate::php_config::{
    branch_from_version, check_apache_php_compatibility, list_php_extensions,
    migrate_php_ini_settings, parse_binary_metadata, resolve_active_php_dir,
    scan_installed_versions, switch_php_version,
};
use crate::process::{find_apache_installation, ProcessManager, ServiceKind};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_start_matches('v');
        let core = cleaned.split(['-', '+']).next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
        Some(Self {
            major,
            minor,
            patch,
        })
    }

    pub fn branch(&self) -> String {
        format!("{}.{}", self.major, self.minor)
    }

    pub fn to_string_ver(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SecuritySeverity {
    Patched,
    SecurityPatchAvailable,
    CriticalCve,
    EndOfLife,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamBranchInfo {
    pub branch: String,
    pub latest_version: String,
    pub secure_minimum: Option<String>,
    pub support_state: String, // "active" | "security" | "eol"
    pub eol_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CveAdvisory {
    pub id: String,
    pub severity: String,
    pub branch: Option<String>,
    pub affected_below: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestBinaryPackage {
    pub version: String,
    pub folder_name: Option<String>,
    pub url: String,
    pub sha256: String,
    pub vs_build: Option<String>,
    pub arch: Option<String>,
    pub thread_safe: Option<bool>,
    pub advisory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrixelManifest {
    #[serde(default)]
    pub php: Vec<ManifestBinaryPackage>,
    #[serde(default)]
    pub apache: Vec<ManifestBinaryPackage>,
    #[serde(default)]
    pub mysql: Vec<ManifestBinaryPackage>,
    #[serde(default)]
    pub cves: Vec<CveAdvisory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpgradeRecommendation {
    pub kind: String, // "same_branch" | "latest_active_branch"
    pub target_version: String,
    pub target_branch: String,
    pub target_folder: String,
    pub download_url: Option<String>,
    pub sha256: Option<String>,
    pub vs_build: Option<String>,
    pub arch: Option<String>,
    pub apache_compatible: bool,
    pub compatibility_notes: Vec<String>,
    pub enabled_extensions_count: usize,
    pub is_same_branch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPhpSecurityStatus {
    pub folder_name: String,
    pub current_version: String,
    pub branch: String,
    pub is_active: bool,
    pub severity: SecuritySeverity,
    pub status_label: String,
    pub matching_cves: Vec<CveAdvisory>,
    pub primary_recommendation: Option<UpgradeRecommendation>,
    pub secondary_recommendation: Option<UpgradeRecommendation>,
    pub eol_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceBinaryUpdateStatus {
    pub service: String, // "apache" | "mysql"
    pub current_version: Option<String>,
    pub latest_version: String,
    pub update_available: bool,
    pub download_url: String,
    pub sha256: String,
    pub target_folder: String,
    pub advisory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAuditReport {
    pub checked_at: String,
    pub php_watch_reachable: bool,
    pub php_watch_error: Option<String>,
    pub manifest_loaded: bool,
    pub manifest_error: Option<String>,
    pub upstream_branches: Vec<UpstreamBranchInfo>,
    pub php_statuses: Vec<InstalledPhpSecurityStatus>,
    pub apache_updates: Vec<ServiceBinaryUpdateStatus>,
    pub mysql_updates: Vec<ServiceBinaryUpdateStatus>,
    pub should_prompt_modal: bool,
    pub auto_patch_candidate: Option<UpgradeRecommendation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgressEvent {
    pub package_name: String,
    pub stage: String, // "downloading" | "verifying" | "extracting" | "migrating" | "complete" | "error"
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppUpdateCheckResult {
    pub update_available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
}

/// Parses `php.watch/api/v1/versions/secure` and `php.watch/api/v1/versions/latest` payloads
/// flexibly into `UpstreamBranchInfo` records.
pub fn parse_php_watch_responses(
    secure_json: Option<&serde_json::Value>,
    latest_json: Option<&serde_json::Value>,
) -> Vec<UpstreamBranchInfo> {
    let mut map: HashMap<String, UpstreamBranchInfo> = HashMap::new();

    let extract_entries = |val: &serde_json::Value| -> Vec<(String, serde_json::Value)> {
        let root_obj = val.get("data").unwrap_or(val);
        let mut out = Vec::new();
        if let Some(obj) = root_obj.as_object() {
            for (k, v) in obj {
                out.push((k.clone(), v.clone()));
            }
        } else if let Some(arr) = root_obj.as_array() {
            for item in arr {
                if let Some(ver) = item.get("version").and_then(|v| v.as_str()) {
                    out.push((branch_from_version(ver), item.clone()));
                }
            }
        }
        out
    };

    if let Some(latest) = latest_json {
        for (key, item) in extract_entries(latest) {
            let version = item
                .get("version")
                .and_then(|v| v.as_str())
                .or_else(|| item.as_str())
                .unwrap_or("")
                .to_string();
            if SemVer::parse(&version).is_none() {
                continue;
            }
            let branch = branch_from_version(&version);
            let eol_date = item
                .get("eol")
                .or_else(|| item.get("eolDate"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let support = item
                .get("status")
                .or_else(|| item.get("supportStatus"))
                .and_then(|v| v.as_str())
                .unwrap_or("active")
                .to_lowercase();

            let normalized_branch = if key.contains('.') && key.len() <= 5 {
                key
            } else {
                branch
            };

            map.insert(
                normalized_branch.clone(),
                UpstreamBranchInfo {
                    branch: normalized_branch,
                    latest_version: version,
                    secure_minimum: None,
                    support_state: if support.contains("sec") {
                        "security".to_string()
                    } else if support.contains("eol") {
                        "eol".to_string()
                    } else {
                        "active".to_string()
                    },
                    eol_date,
                },
            );
        }
    }

    if let Some(secure) = secure_json {
        for (key, item) in extract_entries(secure) {
            let version = item
                .get("version")
                .and_then(|v| v.as_str())
                .or_else(|| item.as_str())
                .unwrap_or("")
                .to_string();
            if SemVer::parse(&version).is_none() {
                continue;
            }
            let branch = if key.contains('.') && key.len() <= 5 {
                key
            } else {
                branch_from_version(&version)
            };
            let entry = map.entry(branch.clone()).or_insert_with(|| UpstreamBranchInfo {
                branch,
                latest_version: version.clone(),
                secure_minimum: Some(version.clone()),
                support_state: "security".to_string(),
                eol_date: None,
            });
            entry.secure_minimum = Some(version.clone());
            // Keep highest version between latest and secure
            if let (Some(curr), Some(sec)) = (
                SemVer::parse(&entry.latest_version),
                SemVer::parse(&version),
            ) {
                if sec > curr {
                    entry.latest_version = version;
                }
            }
        }
    }

    let mut list: Vec<UpstreamBranchInfo> = map.into_values().collect();
    list.sort_by(|a, b| b.branch.cmp(&a.branch));
    list
}

/// Evaluates an installed PHP version against upstream branch data, optional CVEs, and manifest packages
/// to compute security severity and safest compatible upgrade recommendations.
pub fn evaluate_php_security(
    current_version: &str,
    folder_name: &str,
    is_active: bool,
    upstream: &[UpstreamBranchInfo],
    manifest: &BrixelManifest,
    apache_meta: Option<(&str, &str)>, // (vs_build, arch)
    enabled_ext_count: usize,
) -> InstalledPhpSecurityStatus {
    let current_sv = SemVer::parse(current_version);
    let branch = branch_from_version(current_version);
    let (_, cur_vs, cur_arch) = parse_binary_metadata(folder_name);

    let same_branch_upstream = upstream.iter().find(|u| u.branch == branch);
    let latest_active_upstream = upstream
        .iter()
        .filter(|u| u.support_state != "eol")
        .max_by(|a, b| {
            SemVer::parse(&a.latest_version).cmp(&SemVer::parse(&b.latest_version))
        });

    // Check matching CVEs from manifest advisory feed
    let matching_cves: Vec<CveAdvisory> = manifest
        .cves
        .iter()
        .filter(|cve| {
            if let Some(ref b) = cve.branch {
                if b != &branch {
                    return false;
                }
            }
            match (current_sv, SemVer::parse(&cve.affected_below)) {
                (Some(cur), Some(threshold)) => cur < threshold,
                _ => false,
            }
        })
        .cloned()
        .collect();

    let mut severity = SecuritySeverity::Unknown;
    let mut status_label = "Upstream Status Unknown".to_string();
    let mut eol_date = None;
    let mut primary_recommendation = None;
    let mut secondary_recommendation = None;

    if let Some(cur_sv) = current_sv {
        if let Some(branch_info) = same_branch_upstream {
            eol_date = branch_info.eol_date.clone();
            let latest_in_branch = SemVer::parse(&branch_info.latest_version);
            let secure_min = branch_info
                .secure_minimum
                .as_deref()
                .and_then(SemVer::parse)
                .or(latest_in_branch);

            if branch_info.support_state == "eol" {
                severity = SecuritySeverity::EndOfLife;
                status_label = "End of Life".to_string();
            } else if !matching_cves.is_empty() {
                severity = SecuritySeverity::CriticalCve;
                status_label = "Critical CVE Alert".to_string();
            } else if let Some(min_sec) = secure_min {
                if cur_sv < min_sec {
                    severity = SecuritySeverity::SecurityPatchAvailable;
                    status_label = "Security Patch Available".to_string();
                } else if let Some(lat) = latest_in_branch {
                    if cur_sv < lat {
                        severity = SecuritySeverity::SecurityPatchAvailable;
                        status_label = "Security Patch Available".to_string();
                    } else {
                        severity = SecuritySeverity::Patched;
                        status_label = "Patched / Secure".to_string();
                    }
                }
            }

            // Primary recommendation: latest patch in the same major.minor branch
            if let Some(lat) = latest_in_branch {
                if cur_sv < lat {
                    primary_recommendation = Some(build_recommendation(
                        "same_branch",
                        &branch_info.latest_version,
                        &branch_info.branch,
                        cur_vs.as_deref(),
                        cur_arch.as_deref(),
                        apache_meta,
                        manifest,
                        enabled_ext_count,
                        true,
                    ));
                }
            }
        } else if !upstream.is_empty() {
            // Branch not present in active/secure php.watch feeds => End of Life
            severity = if !matching_cves.is_empty() {
                SecuritySeverity::CriticalCve
            } else {
                SecuritySeverity::EndOfLife
            };
            status_label = if !matching_cves.is_empty() {
                "Critical CVE Alert (EOL Branch)".to_string()
            } else {
                "End of Life".to_string()
            };
        } else if !matching_cves.is_empty() {
            severity = SecuritySeverity::CriticalCve;
            status_label = "Critical CVE Alert".to_string();
        }

        // Secondary recommendation: newest actively supported stable branch (if different branch)
        if let Some(newest) = latest_active_upstream {
            if newest.branch != branch {
                if let Some(newest_sv) = SemVer::parse(&newest.latest_version) {
                    if newest_sv > cur_sv {
                        secondary_recommendation = Some(build_recommendation(
                            "latest_active_branch",
                            &newest.latest_version,
                            &newest.branch,
                            cur_vs.as_deref(),
                            cur_arch.as_deref(),
                            apache_meta,
                            manifest,
                            enabled_ext_count,
                            false,
                        ));
                    }
                }
            }
        }
    }

    InstalledPhpSecurityStatus {
        folder_name: folder_name.to_string(),
        current_version: current_version.to_string(),
        branch,
        is_active,
        severity,
        status_label,
        matching_cves,
        primary_recommendation,
        secondary_recommendation,
        eol_date,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_recommendation(
    kind: &str,
    target_version: &str,
    target_branch: &str,
    cur_vs: Option<&str>,
    cur_arch: Option<&str>,
    apache_meta: Option<(&str, &str)>,
    manifest: &BrixelManifest,
    enabled_ext_count: usize,
    is_same_branch: bool,
) -> UpgradeRecommendation {
    let pkg = manifest
        .php
        .iter()
        .find(|p| p.version == target_version && p.thread_safe.unwrap_or(true));

    let vs_build = pkg
        .and_then(|p| p.vs_build.clone())
        .or_else(|| cur_vs.map(|s| s.to_string()))
        .or_else(|| Some("vs17".to_string()));
    let arch = pkg
        .and_then(|p| p.arch.clone())
        .or_else(|| cur_arch.map(|s| s.to_string()))
        .or_else(|| Some("x64".to_string()));

    let target_folder = pkg
        .and_then(|p| p.folder_name.clone())
        .unwrap_or_else(|| {
            format!(
                "php-{}-Win32-{}-{}",
                target_version,
                vs_build.as_deref().unwrap_or("vs17"),
                arch.as_deref().unwrap_or("x64")
            )
        });

    let mut notes = Vec::new();
    let mut apache_compatible = true;

    if let Some((av, aa)) = apache_meta {
        let pv = vs_build.as_deref().unwrap_or("vs17");
        let pa = arch.as_deref().unwrap_or("x64");
        if !pa.eq_ignore_ascii_case(aa) {
            apache_compatible = false;
            notes.push(format!("Architecture mismatch with Apache ({pa} vs {aa})."));
        } else {
            let compat_vs = pv.eq_ignore_ascii_case(av)
                || ((pv.eq_ignore_ascii_case("vs16") || pv.eq_ignore_ascii_case("vs17"))
                    && (av.eq_ignore_ascii_case("vs16") || av.eq_ignore_ascii_case("vs17")));
            if !compat_vs {
                apache_compatible = false;
                notes.push(format!("VS runtime mismatch with Apache ({pv} vs {av})."));
            } else {
                notes.push(format!("Compatible with Apache ({pv} {pa} Thread Safe)."));
            }
        }
    } else {
        notes.push("Thread Safe x64 Windows build target.".to_string());
    }

    if is_same_branch {
        notes.push("Same-branch security patch: preserves language compatibility.".to_string());
    } else {
        notes.push(
            "Minor/major branch jump: verify project compatibility and any third-party PECL .dll extensions."
                .to_string(),
        );
    }

    if pkg.is_none() {
        notes.push(
            "No manifest.json download entry configured for this version; configure a manifest URL or place the official Thread Safe ZIP into bin/php/."
                .to_string(),
        );
    }

    UpgradeRecommendation {
        kind: kind.to_string(),
        target_version: target_version.to_string(),
        target_branch: target_branch.to_string(),
        target_folder,
        download_url: pkg.map(|p| p.url.clone()),
        sha256: pkg.map(|p| p.sha256.clone()),
        vs_build,
        arch,
        apache_compatible,
        compatibility_notes: notes,
        enabled_extensions_count: enabled_ext_count,
        is_same_branch,
    }
}

/// Runs the full PHP, Apache, and MySQL security & update check against `php.watch` and optional `manifest.json`.
pub async fn check_security_updates(cfg: &BrixelConfig) -> SecurityAuditReport {
    let client = reqwest::Client::builder()
        .user_agent("Brixel/0.1 (Windows Local Web Server Manager)")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut php_watch_reachable = false;
    let mut php_watch_errors = Vec::new();

    let secure_json = match client
        .get("https://php.watch/api/v1/versions/secure")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<serde_json::Value>().await {
            Ok(v) => {
                php_watch_reachable = true;
                Some(v)
            }
            Err(e) => {
                php_watch_errors.push(format!("Invalid php.watch secure JSON: {e}"));
                None
            }
        },
        Ok(resp) => {
            php_watch_errors.push(format!("php.watch /secure returned HTTP {}", resp.status()));
            None
        }
        Err(e) => {
            php_watch_errors.push(format!("Failed to reach php.watch /secure: {e}"));
            None
        }
    };

    let latest_json = match client
        .get("https://php.watch/api/v1/versions/latest")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<serde_json::Value>().await {
            Ok(v) => {
                php_watch_reachable = true;
                Some(v)
            }
            Err(e) => {
                php_watch_errors.push(format!("Invalid php.watch latest JSON: {e}"));
                None
            }
        },
        Ok(resp) => {
            php_watch_errors.push(format!("php.watch /latest returned HTTP {}", resp.status()));
            None
        }
        Err(e) => {
            php_watch_errors.push(format!("Failed to reach php.watch /latest: {e}"));
            None
        }
    };

    let upstream_branches = parse_php_watch_responses(secure_json.as_ref(), latest_json.as_ref());

    // Fetch optional configurable manifest.json
    let mut manifest = BrixelManifest::default();
    let mut manifest_loaded = false;
    let mut manifest_error = None;
    if let Ok(Some(url)) = validate_manifest_url(&cfg.manifest_url) {
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<BrixelManifest>().await {
                Ok(m) => {
                    manifest = m;
                    manifest_loaded = true;
                }
                Err(e) => manifest_error = Some(format!("Invalid manifest.json schema: {e}")),
            },
            Ok(resp) => {
                manifest_error = Some(format!("Manifest URL returned HTTP {}", resp.status()));
            }
            Err(e) => {
                manifest_error = Some(format!("Failed to fetch manifest.json: {e}"));
            }
        }
    }

    let inventory = scan_installed_versions(cfg);
    let active_apache_meta = inventory
        .apache
        .iter()
        .find(|a| a.is_active)
        .and_then(|a| match (&a.vs_build, &a.arch) {
            (Some(v), Some(ar)) => Some((v.clone(), ar.clone())),
            _ => None,
        });
    let apache_meta_ref = active_apache_meta
        .as_ref()
        .map(|(v, a)| (v.as_str(), a.as_str()));

    let enabled_ext_count = list_php_extensions(cfg)
        .map(|exts| exts.into_iter().filter(|e| e.enabled).count())
        .unwrap_or(0);

    let mut php_statuses = Vec::new();
    for inst in &inventory.php {
        let st = evaluate_php_security(
            &inst.version,
            &inst.folder_name,
            inst.is_active,
            &upstream_branches,
            &manifest,
            apache_meta_ref,
            enabled_ext_count,
        );
        php_statuses.push(st);
    }

    // Evaluate Apache & MySQL manifest updates
    let current_apache_ver = inventory
        .apache
        .iter()
        .find(|a| a.is_active)
        .map(|a| a.version.clone());
    let apache_updates = eval_binary_updates("apache", current_apache_ver.as_deref(), &manifest.apache);

    let current_mysql_ver = inventory
        .mysql
        .iter()
        .find(|m| m.is_active)
        .map(|m| m.version.clone());
    let mysql_updates = eval_binary_updates("mysql", current_mysql_ver.as_deref(), &manifest.mysql);

    // Determine whether we should show the security modal or auto-patch
    let now_ts = chrono::Utc::now().timestamp();
    let snoozed = cfg
        .remind_later_until
        .map(|until| now_ts < until)
        .unwrap_or(false);

    let active_status = php_statuses.iter().find(|s| s.is_active);
    let auto_patch_candidate = active_status.and_then(|st| {
        if cfg.auto_apply_same_branch_security_patches {
            st.primary_recommendation.clone().filter(|r| {
                r.is_same_branch
                    && r.download_url.is_some()
                    && r.sha256.is_some()
                    && !cfg.skipped_php_versions.contains(&r.target_version)
            })
        } else {
            None
        }
    });

    let should_prompt_modal = !snoozed
        && php_statuses.iter().any(|st| {
            let needs_attention = matches!(
                st.severity,
                SecuritySeverity::SecurityPatchAvailable
                    | SecuritySeverity::CriticalCve
                    | SecuritySeverity::EndOfLife
            );
            let target_skipped = st
                .primary_recommendation
                .as_ref()
                .map(|r| cfg.skipped_php_versions.contains(&r.target_version))
                .unwrap_or(false);
            needs_attention && !target_skipped
        });

    SecurityAuditReport {
        checked_at: chrono::Utc::now().to_rfc3339(),
        php_watch_reachable,
        php_watch_error: if php_watch_errors.is_empty() {
            None
        } else {
            Some(php_watch_errors.join(" | "))
        },
        manifest_loaded,
        manifest_error,
        upstream_branches,
        php_statuses,
        apache_updates,
        mysql_updates,
        should_prompt_modal,
        auto_patch_candidate,
    }
}

fn eval_binary_updates(
    service: &str,
    current_version: Option<&str>,
    packages: &[ManifestBinaryPackage],
) -> Vec<ServiceBinaryUpdateStatus> {
    let cur_sv = current_version.and_then(SemVer::parse);
    packages
        .iter()
        .map(|pkg| {
            let pkg_sv = SemVer::parse(&pkg.version);
            let update_available = match (cur_sv, pkg_sv) {
                (Some(c), Some(p)) => p > c,
                (None, _) => true,
                _ => false,
            };
            let target_folder = pkg
                .folder_name
                .clone()
                .unwrap_or_else(|| format!("{service}-{}", pkg.version));
            ServiceBinaryUpdateStatus {
                service: service.to_string(),
                current_version: current_version.map(|s| s.to_string()),
                latest_version: pkg.version.clone(),
                update_available,
                download_url: pkg.url.clone(),
                sha256: pkg.sha256.clone(),
                target_folder,
                advisory: pkg.advisory.clone(),
            }
        })
        .collect()
}

/// Streams an HTTP(S) URL to `dest_path`, invoking `on_progress(downloaded, total)` per chunk.
/// Removes the partial file if the transfer fails or is interrupted.
pub async fn download_url_to_file<F>(
    client: &reqwest::Client,
    url: &str,
    dest_path: &Path,
    mut on_progress: F,
) -> Result<(u64, Option<u64>), String>
where
    F: FnMut(u64, Option<u64>),
{
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length();
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut out_file = File::create(dest_path)
        .map_err(|e| format!("Failed to create download file {}: {e}", dest_path.display()))?;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(dest_path);
                return Err(format!("Download stream interrupted: {e}"));
            }
        };
        if let Err(e) = out_file.write_all(&chunk) {
            let _ = fs::remove_file(dest_path);
            return Err(format!("Failed writing download file: {e}"));
        }
        downloaded += chunk.len() as u64;
        on_progress(downloaded, total_bytes);
    }

    if let Err(e) = out_file.flush() {
        let _ = fs::remove_file(dest_path);
        return Err(format!("Failed to flush download file: {e}"));
    }
    Ok((downloaded, total_bytes))
}

/// Computes lowercase hex SHA-256 of a file and verifies it against `expected_hex`.
pub fn verify_file_sha256(file_path: &Path, expected_hex: &str) -> Result<String, String> {
    let expected = expected_hex.trim().to_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid SHA-256 checksum format (expected 64 hex characters).".to_string());
    }

    let mut file = File::open(file_path)
        .map_err(|e| format!("Failed to open downloaded file for checksum verification: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed reading downloaded file during SHA-256 check: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex::encode(hasher.finalize());
    if actual != expected {
        return Err(format!(
            "SHA-256 verification FAILED! Expected {expected}, got {actual}. Download deleted."
        ));
    }
    Ok(actual)
}

/// Safely extracts a ZIP archive into `dest_dir` with Zip-Slip path traversal protection.
pub fn safe_extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed to open ZIP {}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid ZIP archive {}: {e}", zip_path.display()))?;

    // Detect if all entries share a single top-level directory (e.g., Apache24/ or mysql-8.4.x/)
    let mut single_root: Option<String> = None;
    let mut all_share_root = archive.len() > 0;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if let Some(Component::Normal(first)) = Path::new(entry.name()).components().next() {
                let first_str = first.to_string_lossy().to_string();
                match &single_root {
                    None => single_root = Some(first_str),
                    Some(prev) if prev != &first_str => {
                        all_share_root = false;
                        break;
                    }
                    _ => {}
                }
            } else {
                all_share_root = false;
                break;
            }
        }
    }

    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create destination {}: {e}", dest_dir.display()))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;
        let raw_path = entry
            .enclosed_name()
            .ok_or_else(|| format!("Blocked unsafe ZIP entry path (Zip Slip): {}", entry.name()))?;

        let rel_path = if all_share_root {
            if let Some(ref top) = single_root {
                raw_path.strip_prefix(top).unwrap_or(raw_path.as_path())
            } else {
                raw_path.as_path()
            }
        } else {
            raw_path.as_path()
        };

        if rel_path.as_os_str().is_empty() {
            continue;
        }
        let out_path = dest_dir.join(rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed to create dir {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
            }
            let mut outfile = File::create(&out_path)
                .map_err(|e| format!("Failed to create file {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Failed to extract {}: {e}", out_path.display()))?;
        }
    }
    Ok(())
}

/// Downloads a ZIP, verifies SHA-256 before extraction, extracts into a NEW versioned folder,
/// migrates `php.ini` (for PHP), and optionally switches active PHP + restarts Apache.
pub async fn download_and_install_package(
    app: Option<&AppHandle>,
    cfg: &mut BrixelConfig,
    process_mgr: &ProcessManager,
    kind: &str, // "php" | "apache" | "mysql"
    target_folder: &str,
    download_url: &str,
    expected_sha256: &str,
    switch_after_install: bool,
) -> Result<String, String> {
    if target_folder.trim().is_empty()
        || target_folder.contains("..")
        || target_folder.contains('/')
        || target_folder.contains('\\')
    {
        return Err("Invalid target folder name.".to_string());
    }
    if !(download_url.starts_with("https://") || download_url.starts_with("http://")) {
        return Err("Download URL must use HTTPS or HTTP.".to_string());
    }

    let root = PathBuf::from(&cfg.root_path);
    let staging_dir = root.join("tmp").join("staging");
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Failed to create staging dir: {e}"))?;

    let dest_parent = match kind {
        "php" => root.join("bin").join("php"),
        "apache" => root.join("bin").join("apache"),
        "mysql" => root.join("bin").join("mysql"),
        _ => return Err(format!("Unsupported package kind: {kind}")),
    };
    let dest_dir = dest_parent.join(target_folder);
    if dest_dir.exists() {
        return Err(format!(
            "Target version folder already exists at {}. Remove or switch to it instead of overwriting.",
            dest_dir.display()
        ));
    }

    let zip_path = staging_dir.join(format!("{target_folder}.zip"));
    emit_progress(
        app,
        target_folder,
        "downloading",
        0,
        None,
        Some(0),
        "Downloading archive...",
    );

    let client = reqwest::Client::builder()
        .user_agent("Brixel/0.1")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length();
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    {
        let mut out_file = File::create(&zip_path)
            .map_err(|e| format!("Failed to create staging zip: {e}"))?;
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Download stream interrupted: {e}"))?;
            out_file
                .write_all(&chunk)
                .map_err(|e| format!("Failed writing staging zip: {e}"))?;
            downloaded += chunk.len() as u64;
            let pct = total_bytes.map(|tot| ((downloaded.saturating_mul(100)) / tot.max(1)).min(100) as u8);
            emit_progress(
                app,
                target_folder,
                "downloading",
                downloaded,
                total_bytes,
                pct,
                "Downloading archive...",
            );
        }
        out_file
            .flush()
            .map_err(|e| format!("Failed to flush staging zip: {e}"))?;
    }

    emit_progress(
        app,
        target_folder,
        "verifying",
        downloaded,
        total_bytes,
        Some(100),
        "Verifying SHA-256 checksum...",
    );

    if let Err(err) = verify_file_sha256(&zip_path, expected_sha256) {
        let _ = fs::remove_file(&zip_path);
        emit_progress(app, target_folder, "error", 0, None, None, &err);
        return Err(err);
    }

    emit_progress(
        app,
        target_folder,
        "extracting",
        downloaded,
        total_bytes,
        Some(100),
        "Extracting into versioned folder...",
    );

    if let Err(err) = safe_extract_zip(&zip_path, &dest_dir) {
        let _ = fs::remove_dir_all(&dest_dir);
        let _ = fs::remove_file(&zip_path);
        emit_progress(app, target_folder, "error", 0, None, None, &err);
        return Err(err);
    }
    let _ = fs::remove_file(&zip_path);

    if kind == "php" {
        emit_progress(
            app,
            target_folder,
            "migrating",
            downloaded,
            total_bytes,
            Some(100),
            "Migrating php.ini settings and extensions...",
        );

        if let Ok(prev_dir) = resolve_active_php_dir(cfg) {
            let prev_ini = prev_dir.join("php.ini");
            if prev_ini.is_file() {
                let _ = migrate_php_ini_settings(&prev_ini, &dest_dir);
            }
        }

        // Validate Apache compatibility if switching
        if switch_after_install {
            let apache_was_running = process_mgr.is_running(ServiceKind::Apache);
            let (_, php_vs, php_arch) = parse_binary_metadata(target_folder);
            if let Ok((ap_ver, _)) =
                find_apache_installation(&root, cfg.active_apache_version.as_deref())
            {
                let (_, av, aa) = parse_binary_metadata(&ap_ver);
                let (compat, note) = check_apache_php_compatibility(
                    &dest_dir,
                    php_vs.as_deref(),
                    php_arch.as_deref(),
                    av.as_deref(),
                    aa.as_deref(),
                );
                if !compat {
                    let msg = note.unwrap_or_else(|| "Apache compatibility check failed.".into());
                    return Err(format!(
                        "Installed to {target_folder}, but did not switch because: {msg}"
                    ));
                }
            }

            switch_php_version(cfg, target_folder)?;
            if apache_was_running {
                process_mgr.restart_service(cfg, ServiceKind::Apache, app)?;
            }
        }
    } else if kind == "apache" && switch_after_install {
        let was_running = process_mgr.is_running(ServiceKind::Apache);
        cfg.active_apache_version = Some(target_folder.to_string());
        if was_running {
            process_mgr.restart_service(cfg, ServiceKind::Apache, app)?;
        }
    } else if kind == "mysql" && switch_after_install {
        let was_running = process_mgr.is_running(ServiceKind::Mysql);
        cfg.active_mysql_version = Some(target_folder.to_string());
        if was_running {
            process_mgr.restart_service(cfg, ServiceKind::Mysql, app)?;
        }
    }

    emit_progress(
        app,
        target_folder,
        "complete",
        downloaded,
        total_bytes,
        Some(100),
        &format!("Installed {target_folder} successfully."),
    );

    Ok(format!("Successfully installed {target_folder}."))
}

fn emit_progress(
    app: Option<&AppHandle>,
    package_name: &str,
    stage: &str,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    percent: Option<u8>,
    message: &str,
) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "download-progress",
            &DownloadProgressEvent {
                package_name: package_name.to_string(),
                stage: stage.to_string(),
                downloaded_bytes,
                total_bytes,
                percent,
                message: message.to_string(),
            },
        );
    }
}

/// Checks Brixel desktop app updates via `tauri-plugin-updater`.
pub async fn check_brixel_app_update(app: &AppHandle) -> AppUpdateCheckResult {
    use tauri_plugin_updater::UpdaterExt;

    let current_version = app.package_info().version.to_string();
    match app.updater() {
        Ok(updater) => match updater.check().await {
            Ok(Some(update)) => AppUpdateCheckResult {
                update_available: true,
                current_version,
                latest_version: Some(update.version.clone()),
                notes: update.body.clone(),
                error: None,
            },
            Ok(None) => AppUpdateCheckResult {
                update_available: false,
                current_version,
                latest_version: None,
                notes: None,
                error: None,
            },
            Err(e) => AppUpdateCheckResult {
                update_available: false,
                current_version,
                latest_version: None,
                notes: None,
                error: Some(format!("App updater check unavailable: {e}")),
            },
        },
        Err(e) => AppUpdateCheckResult {
            update_available: false,
            current_version,
            latest_version: None,
            notes: None,
            error: Some(format!(
                "App updater endpoints/pubkey not configured in this build ({e})."
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn evaluates_same_branch_patch_vs_eol_vs_cve() {
        let upstream = vec![
            UpstreamBranchInfo {
                branch: "8.5".to_string(),
                latest_version: "8.5.12".to_string(),
                secure_minimum: Some("8.5.12".to_string()),
                support_state: "active".to_string(),
                eol_date: Some("2029-12-31".to_string()),
            },
            UpstreamBranchInfo {
                branch: "8.3".to_string(),
                latest_version: "8.3.36".to_string(),
                secure_minimum: Some("8.3.36".to_string()),
                support_state: "security".to_string(),
                eol_date: Some("2027-12-31".to_string()),
            },
        ];

        let manifest = BrixelManifest {
            cves: vec![CveAdvisory {
                id: "CVE-2026-109618".to_string(),
                severity: "critical".to_string(),
                branch: Some("8.3".to_string()),
                affected_below: "8.3.36".to_string(),
                summary: "PHP2Shell RCE vulnerability".to_string(),
            }],
            ..Default::default()
        };

        // Vulnerable 8.3.35 -> Critical CVE + primary recommendation 8.3.36 (same branch!)
        let vuln = evaluate_php_security(
            "8.3.35",
            "php-8.3.35-Win32-vs16-x64",
            true,
            &upstream,
            &manifest,
            Some(("vs17", "x64")),
            5,
        );
        assert_eq!(vuln.severity, SecuritySeverity::CriticalCve);
        assert_eq!(vuln.matching_cves.len(), 1);
        let primary = vuln.primary_recommendation.unwrap();
        assert_eq!(primary.target_version, "8.3.36");
        assert!(primary.is_same_branch);
        assert!(primary.apache_compatible);
        let secondary = vuln.secondary_recommendation.unwrap();
        assert_eq!(secondary.target_version, "8.5.12");
        assert!(!secondary.is_same_branch);

        // Patched 8.3.36 -> Patched / Secure
        let patched = evaluate_php_security(
            "8.3.36",
            "php-8.3.36-Win32-vs16-x64",
            true,
            &upstream,
            &manifest,
            Some(("vs17", "x64")),
            5,
        );
        assert_eq!(patched.severity, SecuritySeverity::Patched);
        assert!(patched.primary_recommendation.is_none());

        // EOL 8.1.30 -> EndOfLife + secondary recommendation 8.5.12
        let eol = evaluate_php_security(
            "8.1.30",
            "php-8.1.30-Win32-vs16-x64",
            false,
            &upstream,
            &manifest,
            Some(("vs17", "x64")),
            2,
        );
        assert_eq!(eol.severity, SecuritySeverity::EndOfLife);
        assert_eq!(eol.secondary_recommendation.unwrap().target_version, "8.5.12");
    }

    #[test]
    fn verifies_sha256_pass_and_mismatch() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("payload.zip");
        fs::write(&file_path, b"brixel-test-payload").unwrap();

        let mut hasher = Sha256::new();
        hasher.update(b"brixel-test-payload");
        let valid_hex = hex::encode(hasher.finalize());

        assert!(verify_file_sha256(&file_path, &valid_hex).is_ok());
        assert!(
            verify_file_sha256(
                &file_path,
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .is_err()
        );
    }
}


pub mod config;
pub mod junction;
pub mod php_config;
pub mod process;
pub mod stack_installer;
pub mod updater;
pub mod vhosts;

use config::{
    effective_projects_dir, ensure_directory_layout, load_or_init_config, resolve_root_path,
    save_config_to_root, save_root_pointer, validate_manifest_url, validate_path_input,
    validate_port, BrixelConfig, DirectoryLayoutStatus, LinkedProject,
};
use php_config::{
    fetch_php_info, list_php_extensions, read_php_ini_settings, scan_installed_versions,
    switch_php_version, toggle_php_extension, update_php_ini_settings, InstalledVersionsInventory,
    PhpExtension, PhpInfoResult, PhpIniSettings,
};
use process::{LogEntry, ProcessManager, ServiceKind, ServiceStatus};
use stack_installer::{
    check_first_run_status, import_from_laragon, install_default_stack, FirstRunStatus,
    StackInstallSummary,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use updater::{
    check_brixel_app_update, check_security_updates, download_and_install_package,
    AppUpdateCheckResult, SecurityAuditReport,
};
use vhosts::{
    read_brixel_hosts_entries, scan_projects, sync_vhosts, sync_windows_hosts_elevated,
    validate_test_domain, ProjectVhost, VhostSyncResult, WatcherState,
};

#[derive(serde::Serialize)]
struct RuntimeMeta {
    app_version: String,
    local_ip: String,
    has_ssl_certs: bool,
    root_label: String,
}

pub struct AppState {
    pub config: Mutex<BrixelConfig>,
    pub process_mgr: Arc<ProcessManager>,
    pub watcher: Arc<WatcherState>,
}

fn attach_project_watcher(app: &AppHandle, state: &AppState) {
    let dir = {
        let cfg = state.config.lock().unwrap();
        effective_projects_dir(&cfg)
    };
    if !dir.is_dir() {
        return;
    }
    let app_handle = app.clone();
    let _ = state.watcher.watch_directory(&dir, move || {
        if let Some(st) = app_handle.try_state::<AppState>() {
            let cfg = st.config.lock().unwrap().clone();
            match sync_vhosts(&cfg) {
                Ok(sync_res) => {
                    let _ = app_handle.emit("vhosts-updated", &sync_res);
                    if st.process_mgr.is_running(ServiceKind::Apache) {
                        let _ = st.process_mgr.restart_service(&cfg, ServiceKind::Apache, Some(&app_handle));
                    }
                }
                Err(err) => {
                    st.process_mgr
                        .push_log(Some(&app_handle), "apache", "error", &err);
                }
            }
        }
    });
}

#[tauri::command]
fn get_config(state: State<AppState>) -> Result<BrixelConfig, String> {
    Ok(state.config.lock().unwrap().clone())
}

#[tauri::command]
fn get_directory_layout(state: State<AppState>) -> Result<DirectoryLayoutStatus, String> {
    let cfg = state.config.lock().unwrap();
    let mut layout = ensure_directory_layout(std::path::Path::new(&cfg.root_path))?;
    layout.effective_projects_dir = effective_projects_dir(&cfg).to_string_lossy().to_string();
    Ok(layout)
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<AppState>,
    root_path: Option<String>,
    projects_dir: Option<String>,
    apache_port: u16,
    apache_ssl_port: u16,
    mysql_port: u16,
    manifest_url: Option<String>,
    auto_apply_same_branch_security_patches: bool,
    auto_update_hosts: bool,
    first_launch_completed: Option<bool>,
) -> Result<BrixelConfig, String> {
    validate_port(apache_port, "Apache HTTP")?;
    validate_port(apache_ssl_port, "Apache HTTPS")?;
    validate_port(mysql_port, "MySQL")?;
    let clean_manifest = validate_manifest_url(&manifest_url)?;

    let mut cfg = state.config.lock().unwrap().clone();
    if let Some(ref rp) = root_path {
        let new_root = validate_path_input(rp)?;
        ensure_directory_layout(&new_root)?;
        save_root_pointer(&new_root)?;
        cfg.root_path = new_root.to_string_lossy().to_string();
    }

    if let Some(pd) = projects_dir {
        let trimmed = pd.trim();
        if trimmed.is_empty() {
            cfg.projects_dir = None;
        } else {
            let p = validate_path_input(trimmed)?;
            if !p.exists() || !p.is_dir() {
                return Err(format!(
                    "Selected projects directory does not exist: {}",
                    p.display()
                ));
            }
            cfg.projects_dir = Some(p.to_string_lossy().to_string());
        }
    }

    cfg.apache_port = apache_port;
    cfg.apache_ssl_port = apache_ssl_port;
    cfg.mysql_port = mysql_port;
    cfg.manifest_url = clean_manifest;
    cfg.auto_apply_same_branch_security_patches = auto_apply_same_branch_security_patches;
    cfg.auto_update_hosts = auto_update_hosts;
    if let Some(fl) = first_launch_completed {
        cfg.first_launch_completed = fl;
    }

    let root = PathBuf::from(&cfg.root_path);
    save_config_to_root(&root, &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    drop(root);

    attach_project_watcher(&app, &state);
    let _ = sync_vhosts(&cfg);
    Ok(cfg)
}

#[tauri::command]
fn set_projects_directory(
    app: AppHandle,
    state: State<AppState>,
    path: String,
) -> Result<BrixelConfig, String> {
    let p = validate_path_input(&path)?;
    if !p.exists() || !p.is_dir() {
        return Err(format!("Directory does not exist: {}", p.display()));
    }
    let mut cfg = state.config.lock().unwrap();
    cfg.projects_dir = Some(p.to_string_lossy().to_string());
    cfg.first_launch_completed = true;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    let cloned = cfg.clone();
    drop(cfg);

    attach_project_watcher(&app, &state);
    let _ = sync_vhosts(&cloned);
    Ok(cloned)
}

#[tauri::command]
fn get_services_status(state: State<AppState>) -> Result<Vec<ServiceStatus>, String> {
    let cfg = state.config.lock().unwrap();
    Ok(state.process_mgr.all_statuses(&cfg))
}

#[tauri::command]
fn start_service(
    app: AppHandle,
    state: State<AppState>,
    service: ServiceKind,
) -> Result<ServiceStatus, String> {
    let cfg = state.config.lock().unwrap().clone();
    state.process_mgr.start_service(&cfg, service, Some(&app))
}

#[tauri::command]
fn stop_service(
    app: AppHandle,
    state: State<AppState>,
    service: ServiceKind,
) -> Result<ServiceStatus, String> {
    let cfg = state.config.lock().unwrap().clone();
    state.process_mgr.stop_service(&cfg, service, Some(&app))
}

#[tauri::command]
fn restart_service(
    app: AppHandle,
    state: State<AppState>,
    service: ServiceKind,
) -> Result<ServiceStatus, String> {
    let cfg = state.config.lock().unwrap().clone();
    state.process_mgr.restart_service(&cfg, service, Some(&app))
}

#[tauri::command]
fn start_all_services(app: AppHandle, state: State<AppState>) -> Result<Vec<ServiceStatus>, String> {
    let cfg = state.config.lock().unwrap().clone();
    let mut errors = Vec::new();
    if let Err(e) = state.process_mgr.start_service(&cfg, ServiceKind::Apache, Some(&app)) {
        errors.push(format!("Apache: {e}"));
    }
    if let Err(e) = state.process_mgr.start_service(&cfg, ServiceKind::Mysql, Some(&app)) {
        errors.push(format!("MySQL: {e}"));
    }
    if errors.is_empty() {
        Ok(state.process_mgr.all_statuses(&cfg))
    } else {
        Err(errors.join(" | "))
    }
}

#[tauri::command]
fn stop_all_services(app: AppHandle, state: State<AppState>) -> Result<Vec<ServiceStatus>, String> {
    let cfg = state.config.lock().unwrap().clone();
    state.process_mgr.stop_all(&cfg, Some(&app));
    Ok(state.process_mgr.all_statuses(&cfg))
}

#[tauri::command]
fn get_service_logs(state: State<AppState>) -> Result<Vec<LogEntry>, String> {
    Ok(state.process_mgr.get_logs())
}

#[tauri::command]
fn clear_service_logs(state: State<AppState>) -> Result<(), String> {
    state.process_mgr.clear_logs();
    Ok(())
}

#[tauri::command]
fn list_installed_versions(state: State<AppState>) -> Result<InstalledVersionsInventory, String> {
    let cfg = state.config.lock().unwrap();
    Ok(scan_installed_versions(&cfg))
}

#[tauri::command]
fn switch_php(
    app: AppHandle,
    state: State<AppState>,
    folder_name: String,
) -> Result<String, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let apache_was_running = state.process_mgr.is_running(ServiceKind::Apache);

    let msg = switch_php_version(&mut cfg, &folder_name)?;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();

    if apache_was_running {
        state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app))?;
    }
    Ok(msg)
}

#[tauri::command]
fn switch_apache_or_mysql_version(
    app: AppHandle,
    state: State<AppState>,
    service: ServiceKind,
    folder_name: String,
) -> Result<String, String> {
    if folder_name.trim().is_empty()
        || folder_name.contains("..")
        || folder_name.contains('/')
        || folder_name.contains('\\')
    {
        return Err("Invalid version folder name.".to_string());
    }
    let mut cfg = state.config.lock().unwrap().clone();
    let was_running = state.process_mgr.is_running(service);
    match service {
        ServiceKind::Apache => cfg.active_apache_version = Some(folder_name.clone()),
        ServiceKind::Mysql => cfg.active_mysql_version = Some(folder_name.clone()),
    }
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    if was_running {
        state.process_mgr.restart_service(&cfg, service, Some(&app))?;
    }
    Ok(format!("Switched active version to {folder_name}."))
}

#[tauri::command]
fn list_projects(state: State<AppState>) -> Result<Vec<ProjectVhost>, String> {
    let cfg = state.config.lock().unwrap();
    Ok(scan_projects(&cfg))
}

#[tauri::command]
fn sync_virtual_hosts(app: AppHandle, state: State<AppState>) -> Result<VhostSyncResult, String> {
    let cfg = state.config.lock().unwrap().clone();
    let res = sync_vhosts(&cfg)?;
    if state.process_mgr.is_running(ServiceKind::Apache) {
        state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app))?;
    }
    Ok(res)
}

#[tauri::command]
fn add_linked_project(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    path: String,
    domain: Option<String>,
) -> Result<VhostSyncResult, String> {
    let p = validate_path_input(&path)?;
    if !p.exists() || !p.is_dir() {
        return Err(format!("Project folder does not exist: {}", p.display()));
    }
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Project name cannot be empty.".to_string());
    }
    let clean_domain = match domain {
        Some(ref d) if !d.trim().is_empty() => Some(validate_test_domain(d)?),
        _ => None,
    };

    let mut cfg = state.config.lock().unwrap().clone();
    let norm = p.to_string_lossy().to_lowercase();
    cfg.linked_projects
        .retain(|lp| lp.path.to_lowercase() != norm);
    cfg.linked_projects.push(LinkedProject {
        name: clean_name,
        path: p.to_string_lossy().to_string(),
        domain: clean_domain,
    });

    let res = sync_vhosts(&cfg)?;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    if state.process_mgr.is_running(ServiceKind::Apache) {
        state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app))?;
    }
    Ok(res)
}

#[tauri::command]
fn remove_linked_project(
    app: AppHandle,
    state: State<AppState>,
    path: String,
) -> Result<VhostSyncResult, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let norm = path.trim().to_lowercase();
    cfg.linked_projects
        .retain(|lp| lp.path.to_lowercase() != norm);
    let res = sync_vhosts(&cfg)?;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    if state.process_mgr.is_running(ServiceKind::Apache) {
        state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app))?;
    }
    Ok(res)
}

#[tauri::command]
fn sync_hosts_file(state: State<AppState>) -> Result<String, String> {
    let cfg = state.config.lock().unwrap().clone();
    let projects = scan_projects(&cfg);
    let domains: Vec<String> = projects
        .into_iter()
        .filter(|p| p.exists_on_disk)
        .map(|p| p.domain)
        .collect();
    sync_windows_hosts_elevated(std::path::Path::new(&cfg.root_path), &domains)
}

#[tauri::command]
fn get_php_info(state: State<AppState>) -> Result<PhpInfoResult, String> {
    let cfg = state.config.lock().unwrap();
    fetch_php_info(&cfg)
}

#[tauri::command]
fn get_php_ini_settings(state: State<AppState>) -> Result<PhpIniSettings, String> {
    let cfg = state.config.lock().unwrap();
    read_php_ini_settings(&cfg)
}

#[tauri::command]
fn save_php_ini_settings(
    app: AppHandle,
    state: State<AppState>,
    settings: PhpIniSettings,
) -> Result<PhpIniSettings, String> {
    let cfg = state.config.lock().unwrap().clone();
    let updated = update_php_ini_settings(&cfg, &settings)?;
    if state.process_mgr.is_running(ServiceKind::Apache) {
        let _ = state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app));
    }
    Ok(updated)
}

#[tauri::command]
fn get_php_extensions(state: State<AppState>) -> Result<Vec<PhpExtension>, String> {
    let cfg = state.config.lock().unwrap();
    list_php_extensions(&cfg)
}

#[tauri::command]
fn set_php_extension(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    enable: bool,
) -> Result<Vec<PhpExtension>, String> {
    let cfg = state.config.lock().unwrap().clone();
    let exts = toggle_php_extension(&cfg, &name, enable)?;
    if state.process_mgr.is_running(ServiceKind::Apache) {
        let _ = state
            .process_mgr
            .restart_service(&cfg, ServiceKind::Apache, Some(&app));
    }
    Ok(exts)
}

#[tauri::command]
async fn run_security_audit(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SecurityAuditReport, String> {
    let cfg_snapshot = state.config.lock().unwrap().clone();
    let report = check_security_updates(&cfg_snapshot).await;

    // If opt-in auto-apply same-branch security patch is enabled and candidate has verified URL/SHA-256
    if let Some(ref candidate) = report.auto_patch_candidate {
        if let (Some(url), Some(sha)) = (&candidate.download_url, &candidate.sha256) {
            let mut cfg_mut = state.config.lock().unwrap().clone();
            if download_and_install_package(
                Some(&app),
                &mut cfg_mut,
                &state.process_mgr,
                "php",
                &candidate.target_folder,
                url,
                sha,
                true,
            )
            .await
            .is_ok()
            {
                let _ = save_config_to_root(std::path::Path::new(&cfg_mut.root_path), &cfg_mut);
                *state.config.lock().unwrap() = cfg_mut.clone();
                return Ok(check_security_updates(&cfg_mut).await);
            }
        }
    }

    Ok(report)
}

#[tauri::command]
async fn install_verified_package(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    target_folder: String,
    download_url: String,
    sha256: String,
    switch_after_install: bool,
) -> Result<String, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let msg = download_and_install_package(
        Some(&app),
        &mut cfg,
        &state.process_mgr,
        &kind,
        &target_folder,
        &download_url,
        &sha256,
        switch_after_install,
    )
    .await?;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg;
    Ok(msg)
}

#[tauri::command]
fn get_first_run_status(state: State<AppState>) -> Result<FirstRunStatus, String> {
    let cfg = state.config.lock().unwrap().clone();
    Ok(check_first_run_status(&cfg))
}

#[tauri::command]
async fn install_default_stack_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StackInstallSummary, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let summary = install_default_stack(Some(&app), &mut cfg, &state.process_mgr).await?;
    cfg.first_launch_completed = true;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg;
    Ok(summary)
}

#[tauri::command]
async fn import_from_laragon_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    laragon_bin: Option<String>,
) -> Result<StackInstallSummary, String> {
    let bin_path = match laragon_bin {
        Some(p) if !p.trim().is_empty() => std::path::PathBuf::from(p.trim()),
        _ => stack_installer::detect_laragon_bin()
            .ok_or_else(|| "No Laragon installation detected at C:\\laragon\\bin or D:\\laragon\\bin.".to_string())?,
    };
    if !bin_path.is_dir() {
        return Err(format!(
            "Laragon bin folder not found at {}.",
            bin_path.display()
        ));
    }
    let mut cfg = state.config.lock().unwrap().clone();
    let summary = import_from_laragon(Some(&app), &mut cfg, &state.process_mgr, &bin_path)?;
    cfg.first_launch_completed = true;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg;
    Ok(summary)
}

#[tauri::command]
fn dismiss_first_run_setup(state: State<AppState>) -> Result<BrixelConfig, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    cfg.first_launch_completed = true;
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    Ok(cfg)
}

#[tauri::command]
fn skip_php_version(state: State<AppState>, version: String) -> Result<BrixelConfig, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let clean = version.trim().to_string();
    if !clean.is_empty() && !cfg.skipped_php_versions.contains(&clean) {
        cfg.skipped_php_versions.push(clean);
    }
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    Ok(cfg)
}

#[tauri::command]
fn snooze_security_prompt(state: State<AppState>, hours: i64) -> Result<BrixelConfig, String> {
    let mut cfg = state.config.lock().unwrap().clone();
    let until = chrono::Utc::now().timestamp() + hours.max(1) * 3600;
    cfg.remind_later_until = Some(until);
    save_config_to_root(std::path::Path::new(&cfg.root_path), &cfg)?;
    *state.config.lock().unwrap() = cfg.clone();
    Ok(cfg)
}

#[tauri::command]
async fn check_app_update(app: AppHandle) -> Result<AppUpdateCheckResult, String> {
    Ok(check_brixel_app_update(&app).await)
}

#[tauri::command]
fn get_runtime_meta(app: AppHandle, state: State<AppState>) -> Result<RuntimeMeta, String> {
    let cfg = state.config.lock().unwrap();
    let app_version = app.package_info().version.to_string();
    let local_ip = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|sock| {
            sock.connect("8.8.8.8:80")?;
            sock.local_addr()
        })
        .map(|addr| addr.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let ssl_dir = std::path::Path::new(&cfg.root_path).join("etc").join("ssl");
    let has_ssl_certs = std::fs::read_dir(&ssl_dir)
        .map(|entries| {
            entries.flatten().any(|e| {
                let ext = e
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                ext == "crt" || ext == "pem"
            })
        })
        .unwrap_or(false);

    let root_label = if cfg.root_path.eq_ignore_ascii_case(config::DEFAULT_ROOT_PATH) {
        "default".to_string()
    } else {
        std::path::Path::new(&cfg.root_path)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("default")
            .to_string()
    };

    Ok(RuntimeMeta {
        app_version,
        local_ip,
        has_ssl_certs,
        root_label,
    })
}

#[tauri::command]
fn set_window_title(app: AppHandle, title: String) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.set_title(&title)
            .map_err(|e| format!("Failed to update window title: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn get_brixel_hosts_entries() -> Result<Vec<String>, String> {
    let mut entries: Vec<String> = read_brixel_hosts_entries()?.into_iter().collect();
    entries.sort();
    Ok(entries)
}

#[tauri::command]
fn open_terminal_with_php(state: State<AppState>) -> Result<(), String> {
    let cfg = state.config.lock().unwrap().clone();
    let projects_dir = effective_projects_dir(&cfg);
    if !projects_dir.is_dir() {
        std::fs::create_dir_all(&projects_dir)
            .map_err(|e| format!("Failed to prepare directory {}: {e}", projects_dir.display()))?;
    }
    let active_php_dir = std::path::Path::new(&cfg.root_path)
        .join("bin")
        .join("active-php");
    let existing_path = std::env::var("PATH").unwrap_or_default();
    let combined_path = format!("{};{existing_path}", active_php_dir.display());

    // Prefer Windows Terminal if available, otherwise launch a standalone PowerShell console.
    let wt_res = std::process::Command::new("wt.exe")
        .arg("-d")
        .arg(&projects_dir)
        .env("PATH", &combined_path)
        .spawn();

    match wt_res {
        Ok(_) => Ok(()),
        Err(_) => {
            std::process::Command::new("cmd.exe")
                .args(["/c", "start", "powershell.exe", "-NoExit"])
                .current_dir(&projects_dir)
                .env("PATH", &combined_path)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to launch terminal: {e}"))
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let root_path = resolve_root_path();
    let initial_cfg = load_or_init_config(&root_path).unwrap_or_else(|e| {
        eprintln!("Failed to initialize Brixel config at {}: {e}", root_path.display());
        BrixelConfig::default()
    });
    let _ = sync_vhosts(&initial_cfg);

    let process_mgr = Arc::new(ProcessManager::new());
    let watcher = Arc::new(WatcherState::new());

    let app_state = AppState {
        config: Mutex::new(initial_cfg),
        process_mgr: Arc::clone(&process_mgr),
        watcher,
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app_state)
        .setup(|app| {
            let start_all_i = MenuItem::with_id(app, "start_all", "Start All Services", true, None::<&str>)?;
            let stop_all_i = MenuItem::with_id(app, "stop_all", "Stop All Services", true, None::<&str>)?;
            let open_i = MenuItem::with_id(app, "open", "Open Brixel", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit Brixel", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&start_all_i, &stop_all_i, &open_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Brixel — Local Web Server Manager")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "start_all" => {
                        if let Some(st) = app.try_state::<AppState>() {
                            let cfg = st.config.lock().unwrap().clone();
                            let _ = st.process_mgr.start_service(&cfg, ServiceKind::Apache, Some(app));
                            let _ = st.process_mgr.start_service(&cfg, ServiceKind::Mysql, Some(app));
                            let _ = app.emit("services-changed", ());
                        }
                    }
                    "stop_all" => {
                        if let Some(st) = app.try_state::<AppState>() {
                            let cfg = st.config.lock().unwrap().clone();
                            st.process_mgr.stop_all(&cfg, Some(app));
                            let _ = app.emit("services-changed", ());
                        }
                    }
                    "open" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        if let Some(st) = app.try_state::<AppState>() {
                            let cfg = st.config.lock().unwrap().clone();
                            st.process_mgr.stop_all(&cfg, Some(app));
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _tray = tray_builder.build(app)?;

            // Start watching configured projects directory
            if let Some(st) = app.try_state::<AppState>() {
                attach_project_watcher(app.handle(), &st);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_directory_layout,
            update_settings,
            set_projects_directory,
            get_services_status,
            start_service,
            stop_service,
            restart_service,
            start_all_services,
            stop_all_services,
            get_service_logs,
            clear_service_logs,
            list_installed_versions,
            switch_php,
            switch_apache_or_mysql_version,
            list_projects,
            sync_virtual_hosts,
            add_linked_project,
            remove_linked_project,
            sync_hosts_file,
            get_php_info,
            get_php_ini_settings,
            save_php_ini_settings,
            get_php_extensions,
            set_php_extension,
            run_security_audit,
            install_verified_package,
            get_first_run_status,
            install_default_stack_cmd,
            import_from_laragon_cmd,
            dismiss_first_run_setup,
            skip_php_version,
            snooze_security_prompt,
            check_app_update,
            get_runtime_meta,
            set_window_title,
            get_brixel_hosts_entries,
            open_terminal_with_php,
        ]);

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building Brixel application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                let cfg = st.config.lock().unwrap().clone();
                st.process_mgr.stop_all(&cfg, Some(app_handle));
            }
        }
    });
}

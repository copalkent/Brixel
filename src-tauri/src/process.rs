use crate::config::{atomic_write_file, effective_projects_dir, to_apache_slash_path, BrixelConfig};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    Apache,
    Mysql,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Running,
    Stopped,
    Error,
    PortInUse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub service: ServiceKind,
    pub name: String,
    pub status: ServiceState,
    pub pid: Option<u32>,
    pub port: u16,
    pub version: Option<String>,
    pub executable_found: bool,
    pub error_message: Option<String>,
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub service: String,
    pub level: String,
    pub message: String,
}

#[cfg(windows)]
pub struct JobObjectGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for JobObjectGuard {}
#[cfg(windows)]
unsafe impl Sync for JobObjectGuard {}

#[cfg(windows)]
impl JobObjectGuard {
    pub fn new() -> Result<Self, String> {
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err("Failed to create Windows Job Object.".to_string());
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(handle);
                return Err("Failed to configure JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.".to_string());
            }

            Ok(Self { handle })
        }
    }

    pub fn assign_process(&self, child: &Child) -> Result<(), String> {
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        let raw_handle = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        unsafe {
            let ok = AssignProcessToJobObject(self.handle, raw_handle);
            if ok == 0 {
                return Err("Failed to assign child process to Windows Job Object.".to_string());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for JobObjectGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

struct RunningChild {
    child: Child,
    pid: u32,
    port: u16,
    version: String,
    started_at: String,
    pid_file: PathBuf,
}

pub struct ProcessManager {
    #[cfg(windows)]
    job: Option<JobObjectGuard>,
    apache: Mutex<Option<RunningChild>>,
    mysql: Mutex<Option<RunningChild>>,
    apache_error: Mutex<Option<(ServiceState, String)>>,
    mysql_error: Mutex<Option<(ServiceState, String)>>,
    logs: Arc<Mutex<VecDeque<LogEntry>>>,
}

impl ProcessManager {
    pub fn new() -> Self {
        #[cfg(windows)]
        let job = match JobObjectGuard::new() {
            Ok(j) => Some(j),
            Err(e) => {
                eprintln!("Warning: {e}");
                None
            }
        };

        Self {
            #[cfg(windows)]
            job,
            apache: Mutex::new(None),
            mysql: Mutex::new(None),
            apache_error: Mutex::new(None),
            mysql_error: Mutex::new(None),
            logs: Arc::new(Mutex::new(VecDeque::with_capacity(600))),
        }
    }

    pub fn push_log(&self, app: Option<&AppHandle>, service: &str, level: &str, message: &str) {
        let trimmed = message.trim_end();
        if trimmed.is_empty() {
            return;
        }
        let entry = LogEntry {
            timestamp: Utc::now().format("%H:%M:%S").to_string(),
            service: service.to_string(),
            level: level.to_string(),
            message: trimmed.to_string(),
        };
        if let Ok(mut buf) = self.logs.lock() {
            if buf.len() >= 500 {
                buf.pop_front();
            }
            buf.push_back(entry.clone());
        }
        if let Some(handle) = app {
            let _ = handle.emit("service-log", &entry);
        }
    }

    pub fn get_logs(&self) -> Vec<LogEntry> {
        self.logs
            .lock()
            .map(|b| b.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_logs(&self) {
        if let Ok(mut buf) = self.logs.lock() {
            buf.clear();
        }
    }

    /// Checks whether a TCP port is currently available on localhost and 0.0.0.0.
    pub fn check_port_available(port: u16) -> Result<(), String> {
        if port == 0 {
            return Err("Invalid port 0.".to_string());
        }
        if TcpListener::bind(("127.0.0.1", port)).is_err()
            || TcpListener::bind(("0.0.0.0", port)).is_err()
        {
            return Err(format!(
                "Port {port} is already in use by another process. Stop the conflicting service or change the port in Settings."
            ));
        }
        Ok(())
    }

    pub fn status(&self, cfg: &BrixelConfig, service: ServiceKind) -> ServiceStatus {
        let root = Path::new(&cfg.root_path);
        match service {
            ServiceKind::Apache => {
                let mut guard = self.apache.lock().unwrap();
                Self::refresh_child_state(&mut guard);

                let resolved = find_apache_installation(root, cfg.active_apache_version.as_deref());
                let (executable_found, resolved_ver) = match resolved {
                    Ok((ver, _)) => (true, Some(ver)),
                    Err(_) => (false, cfg.active_apache_version.clone()),
                };

                if let Some(ref rc) = *guard {
                    ServiceStatus {
                        service,
                        name: "Apache HTTP Server".to_string(),
                        status: ServiceState::Running,
                        pid: Some(rc.pid),
                        port: rc.port,
                        version: Some(rc.version.clone()),
                        executable_found,
                        error_message: None,
                        started_at: Some(rc.started_at.clone()),
                    }
                } else {
                    let err_info = self.apache_error.lock().unwrap().clone();
                    let (status, error_message) = if let Some((st, msg)) = err_info {
                        (st, Some(msg))
                    } else if Self::check_port_available(cfg.apache_port).is_err() {
                        (
                            ServiceState::PortInUse,
                            Some(format!("Port {} is currently occupied.", cfg.apache_port)),
                        )
                    } else {
                        (ServiceState::Stopped, None)
                    };
                    ServiceStatus {
                        service,
                        name: "Apache HTTP Server".to_string(),
                        status,
                        pid: None,
                        port: cfg.apache_port,
                        version: resolved_ver,
                        executable_found,
                        error_message,
                        started_at: None,
                    }
                }
            }
            ServiceKind::Mysql => {
                let mut guard = self.mysql.lock().unwrap();
                Self::refresh_child_state(&mut guard);

                let resolved = find_mysql_installation(root, cfg.active_mysql_version.as_deref());
                let (executable_found, resolved_ver) = match resolved {
                    Ok((ver, _)) => (true, Some(ver)),
                    Err(_) => (false, cfg.active_mysql_version.clone()),
                };

                if let Some(ref rc) = *guard {
                    ServiceStatus {
                        service,
                        name: "MySQL Server".to_string(),
                        status: ServiceState::Running,
                        pid: Some(rc.pid),
                        port: rc.port,
                        version: Some(rc.version.clone()),
                        executable_found,
                        error_message: None,
                        started_at: Some(rc.started_at.clone()),
                    }
                } else {
                    let err_info = self.mysql_error.lock().unwrap().clone();
                    let (status, error_message) = if let Some((st, msg)) = err_info {
                        (st, Some(msg))
                    } else if Self::check_port_available(cfg.mysql_port).is_err() {
                        (
                            ServiceState::PortInUse,
                            Some(format!("Port {} is currently occupied.", cfg.mysql_port)),
                        )
                    } else {
                        (ServiceState::Stopped, None)
                    };
                    ServiceStatus {
                        service,
                        name: "MySQL Server".to_string(),
                        status,
                        pid: None,
                        port: cfg.mysql_port,
                        version: resolved_ver,
                        executable_found,
                        error_message,
                        started_at: None,
                    }
                }
            }
        }
    }

    pub fn all_statuses(&self, cfg: &BrixelConfig) -> Vec<ServiceStatus> {
        vec![
            self.status(cfg, ServiceKind::Apache),
            self.status(cfg, ServiceKind::Mysql),
        ]
    }

    pub fn is_running(&self, service: ServiceKind) -> bool {
        match service {
            ServiceKind::Apache => {
                let mut guard = self.apache.lock().unwrap();
                Self::refresh_child_state(&mut guard);
                guard.is_some()
            }
            ServiceKind::Mysql => {
                let mut guard = self.mysql.lock().unwrap();
                Self::refresh_child_state(&mut guard);
                guard.is_some()
            }
        }
    }

    fn refresh_child_state(slot: &mut Option<RunningChild>) {
        if let Some(rc) = slot.as_mut() {
            match rc.child.try_wait() {
                Ok(Some(_exit)) => {
                    let _ = fs::remove_file(&rc.pid_file);
                    *slot = None;
                }
                Ok(None) => {}
                Err(_) => {
                    let _ = fs::remove_file(&rc.pid_file);
                    *slot = None;
                }
            }
        }
    }

    pub fn start_service(
        &self,
        cfg: &BrixelConfig,
        service: ServiceKind,
        app: Option<&AppHandle>,
    ) -> Result<ServiceStatus, String> {
        match service {
            ServiceKind::Apache => self.start_apache(cfg, app),
            ServiceKind::Mysql => self.start_mysql(cfg, app),
        }
    }

    pub fn stop_service(
        &self,
        cfg: &BrixelConfig,
        service: ServiceKind,
        app: Option<&AppHandle>,
    ) -> Result<ServiceStatus, String> {
        match service {
            ServiceKind::Apache => {
                *self.apache_error.lock().unwrap() = None;
                let mut guard = self.apache.lock().unwrap();
                if let Some(mut rc) = guard.take() {
                    self.push_log(app, "apache", "info", &format!("Stopping Apache (PID {})...", rc.pid));
                    let _ = rc.child.kill();
                    let _ = rc.child.wait();
                    let _ = fs::remove_file(&rc.pid_file);
                    self.push_log(app, "apache", "info", "Apache stopped.");
                }
                drop(guard);
                Ok(self.status(cfg, ServiceKind::Apache))
            }
            ServiceKind::Mysql => {
                *self.mysql_error.lock().unwrap() = None;
                let mut guard = self.mysql.lock().unwrap();
                if let Some(mut rc) = guard.take() {
                    self.push_log(app, "mysql", "info", &format!("Stopping MySQL (PID {})...", rc.pid));
                    let _ = rc.child.kill();
                    let _ = rc.child.wait();
                    let _ = fs::remove_file(&rc.pid_file);
                    self.push_log(app, "mysql", "info", "MySQL stopped.");
                }
                drop(guard);
                Ok(self.status(cfg, ServiceKind::Mysql))
            }
        }
    }

    pub fn restart_service(
        &self,
        cfg: &BrixelConfig,
        service: ServiceKind,
        app: Option<&AppHandle>,
    ) -> Result<ServiceStatus, String> {
        self.stop_service(cfg, service, app)?;
        std::thread::sleep(std::time::Duration::from_millis(250));
        self.start_service(cfg, service, app)
    }

    pub fn stop_all(&self, cfg: &BrixelConfig, app: Option<&AppHandle>) {
        let _ = self.stop_service(cfg, ServiceKind::Apache, app);
        let _ = self.stop_service(cfg, ServiceKind::Mysql, app);
    }

    fn start_apache(&self, cfg: &BrixelConfig, app: Option<&AppHandle>) -> Result<ServiceStatus, String> {
        {
            let mut guard = self.apache.lock().unwrap();
            Self::refresh_child_state(&mut guard);
            if guard.is_some() {
                return Ok(self.status(cfg, ServiceKind::Apache));
            }
        }

        if let Err(err) = Self::check_port_available(cfg.apache_port) {
            *self.apache_error.lock().unwrap() = Some((ServiceState::PortInUse, err.clone()));
            self.push_log(app, "apache", "error", &err);
            return Err(err);
        }

        let root = Path::new(&cfg.root_path);
        let (version, apache_dir) = find_apache_installation(root, cfg.active_apache_version.as_deref())
            .inspect_err(|e| {
                *self.apache_error.lock().unwrap() = Some((ServiceState::Error, e.clone()));
                self.push_log(app, "apache", "error", e);
            })?;
        let httpd_exe = apache_httpd_exe(&apache_dir).ok_or_else(|| {
            let msg = format!("httpd.exe not found inside {}", apache_dir.display());
            *self.apache_error.lock().unwrap() = Some((ServiceState::Error, msg.clone()));
            msg
        })?;

        let conf_path = generate_brixel_httpd_conf(cfg, &apache_dir)?;

        // Validate config syntax via httpd.exe -t before spawning
        test_apache_config(&httpd_exe, &conf_path).inspect_err(|e| {
            *self.apache_error.lock().unwrap() = Some((ServiceState::Error, e.clone()));
            self.push_log(app, "apache", "error", &format!("Apache config test failed: {e}"));
        })?;

        let mut cmd = Command::new(&httpd_exe);
        cmd.arg("-f")
            .arg(&conf_path)
            .arg("-DFOREGROUND")
            .current_dir(&apache_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(|e| {
            let msg = format!("Failed to start httpd.exe: {e}");
            *self.apache_error.lock().unwrap() = Some((ServiceState::Error, msg.clone()));
            self.push_log(app, "apache", "error", &msg);
            msg
        })?;

        #[cfg(windows)]
        if let Some(ref job) = self.job {
            if let Err(e) = job.assign_process(&child) {
                let _ = child.kill();
                return Err(e);
            }
        }

        let pid = child.id();
        let pid_file = root.join("tmp").join("apache.pid");
        let _ = atomic_write_file(&pid_file, pid.to_string().as_bytes());

        self.attach_pipe_loggers("apache", &mut child, app.cloned());
        let error_log_path = root.join("tmp").join("apache-error.log");
        self.spawn_log_tailer("apache", error_log_path, app.cloned());

        *self.apache_error.lock().unwrap() = None;
        *self.apache.lock().unwrap() = Some(RunningChild {
            child,
            pid,
            port: cfg.apache_port,
            version: version.clone(),
            started_at: Utc::now().to_rfc3339(),
            pid_file,
        });

        self.push_log(
            app,
            "apache",
            "info",
            &format!("Apache ({version}) started on port {} (PID {pid}).", cfg.apache_port),
        );
        Ok(self.status(cfg, ServiceKind::Apache))
    }

    fn start_mysql(&self, cfg: &BrixelConfig, app: Option<&AppHandle>) -> Result<ServiceStatus, String> {
        {
            let mut guard = self.mysql.lock().unwrap();
            Self::refresh_child_state(&mut guard);
            if guard.is_some() {
                return Ok(self.status(cfg, ServiceKind::Mysql));
            }
        }

        if let Err(err) = Self::check_port_available(cfg.mysql_port) {
            *self.mysql_error.lock().unwrap() = Some((ServiceState::PortInUse, err.clone()));
            self.push_log(app, "mysql", "error", &err);
            return Err(err);
        }

        let root = Path::new(&cfg.root_path);
        let (version, mysql_dir) = find_mysql_installation(root, cfg.active_mysql_version.as_deref())
            .inspect_err(|e| {
                *self.mysql_error.lock().unwrap() = Some((ServiceState::Error, e.clone()));
                self.push_log(app, "mysql", "error", e);
            })?;
        let mysqld_exe = mysql_mysqld_exe(&mysql_dir).ok_or_else(|| {
            let msg = format!("mysqld.exe not found inside {}", mysql_dir.display());
            *self.mysql_error.lock().unwrap() = Some((ServiceState::Error, msg.clone()));
            msg
        })?;

        // Isolated per-version MySQL data directory
        let data_dir = root.join("data").join(&version);
        fs::create_dir_all(&data_dir)
            .map_err(|e| format!("Failed to create MySQL data directory {}: {e}", data_dir.display()))?;

        if !data_dir.join("mysql").exists() {
            self.push_log(
                app,
                "mysql",
                "info",
                &format!("Initializing isolated MySQL data directory at {}...", data_dir.display()),
            );
            let mut init_cmd = Command::new(&mysqld_exe);
            init_cmd
                .arg("--initialize-insecure")
                .arg(format!("--basedir={}", to_apache_slash_path(&mysql_dir)))
                .arg(format!("--datadir={}", to_apache_slash_path(&data_dir)));
            #[cfg(windows)]
            init_cmd.creation_flags(CREATE_NO_WINDOW);

            let out = init_cmd
                .output()
                .map_err(|e| format!("Failed to initialize MySQL data directory: {e}"))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                let msg = format!("MySQL initialization failed: {stderr}");
                *self.mysql_error.lock().unwrap() = Some((ServiceState::Error, msg.clone()));
                self.push_log(app, "mysql", "error", &msg);
                return Err(msg);
            }
        }

        let error_log_path = root.join("tmp").join("mysql-error.log");
        let pid_file = root.join("tmp").join("mysql.pid");

        let mut cmd = Command::new(&mysqld_exe);
        cmd.arg(format!("--basedir={}", to_apache_slash_path(&mysql_dir)))
            .arg(format!("--datadir={}", to_apache_slash_path(&data_dir)))
            .arg(format!("--port={}", cfg.mysql_port))
            .arg("--console")
            .arg(format!("--log-error={}", to_apache_slash_path(&error_log_path)))
            .arg(format!("--pid-file={}", to_apache_slash_path(&pid_file)))
            .current_dir(&mysql_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(|e| {
            let msg = format!("Failed to start mysqld.exe: {e}");
            *self.mysql_error.lock().unwrap() = Some((ServiceState::Error, msg.clone()));
            self.push_log(app, "mysql", "error", &msg);
            msg
        })?;

        #[cfg(windows)]
        if let Some(ref job) = self.job {
            if let Err(e) = job.assign_process(&child) {
                let _ = child.kill();
                return Err(e);
            }
        }

        let pid = child.id();
        let _ = atomic_write_file(&pid_file, pid.to_string().as_bytes());

        self.attach_pipe_loggers("mysql", &mut child, app.cloned());
        self.spawn_log_tailer("mysql", error_log_path, app.cloned());

        *self.mysql_error.lock().unwrap() = None;
        *self.mysql.lock().unwrap() = Some(RunningChild {
            child,
            pid,
            port: cfg.mysql_port,
            version: version.clone(),
            started_at: Utc::now().to_rfc3339(),
            pid_file,
        });

        self.push_log(
            app,
            "mysql",
            "info",
            &format!("MySQL ({version}) started on port {} (PID {pid}).", cfg.mysql_port),
        );
        Ok(self.status(cfg, ServiceKind::Mysql))
    }

    fn attach_pipe_loggers(&self, service: &str, child: &mut Child, app: Option<AppHandle>) {
        if let Some(stdout) = child.stdout.take() {
            let logs = Arc::clone(&self.logs);
            let svc = service.to_string();
            let app_clone = app.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    emit_line(&logs, app_clone.as_ref(), &svc, "info", &line);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let logs = Arc::clone(&self.logs);
            let svc = service.to_string();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    let level = if line.to_lowercase().contains("error") || line.to_lowercase().contains("crit") {
                        "error"
                    } else {
                        "warn"
                    };
                    emit_line(&logs, app.as_ref(), &svc, level, &line);
                }
            });
        }
    }

    fn spawn_log_tailer(&self, service: &str, log_path: PathBuf, app: Option<AppHandle>) {
        let logs = Arc::clone(&self.logs);
        let svc = service.to_string();
        std::thread::spawn(move || {
            let mut pos: u64 = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
            for _ in 0..3600 {
                std::thread::sleep(std::time::Duration::from_millis(800));
                if let Ok(mut file) = File::open(&log_path) {
                    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
                    if len < pos {
                        pos = 0;
                    }
                    if len > pos && file.seek(SeekFrom::Start(pos)).is_ok() {
                        let mut chunk = String::new();
                        if file.read_to_string(&mut chunk).is_ok() {
                            pos = len;
                            for line in chunk.lines() {
                                let level = if line.to_lowercase().contains("error") {
                                    "error"
                                } else {
                                    "info"
                                };
                                emit_line(&logs, app.as_ref(), &svc, level, line);
                            }
                        }
                    }
                }
            }
        });
    }
}

impl Drop for ProcessManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.apache.lock() {
            if let Some(mut rc) = guard.take() {
                let _ = rc.child.kill();
                let _ = rc.child.wait();
                let _ = fs::remove_file(&rc.pid_file);
            }
        }
        if let Ok(mut guard) = self.mysql.lock() {
            if let Some(mut rc) = guard.take() {
                let _ = rc.child.kill();
                let _ = rc.child.wait();
                let _ = fs::remove_file(&rc.pid_file);
            }
        }
    }
}

fn emit_line(
    logs: &Arc<Mutex<VecDeque<LogEntry>>>,
    app: Option<&AppHandle>,
    service: &str,
    level: &str,
    line: &str,
) {
    let trimmed = line.trim_end();
    if trimmed.is_empty() {
        return;
    }
    let entry = LogEntry {
        timestamp: Utc::now().format("%H:%M:%S").to_string(),
        service: service.to_string(),
        level: level.to_string(),
        message: trimmed.to_string(),
    };
    if let Ok(mut buf) = logs.lock() {
        if buf.len() >= 500 {
            buf.pop_front();
        }
        buf.push_back(entry.clone());
    }
    if let Some(handle) = app {
        let _ = handle.emit("service-log", &entry);
    }
}

pub fn apache_httpd_exe(apache_dir: &Path) -> Option<PathBuf> {
    let bin_exe = apache_dir.join("bin").join("httpd.exe");
    if bin_exe.is_file() {
        return Some(bin_exe);
    }
    let root_exe = apache_dir.join("httpd.exe");
    if root_exe.is_file() {
        return Some(root_exe);
    }
    None
}

pub fn mysql_mysqld_exe(mysql_dir: &Path) -> Option<PathBuf> {
    let bin_exe = mysql_dir.join("bin").join("mysqld.exe");
    if bin_exe.is_file() {
        return Some(bin_exe);
    }
    let root_exe = mysql_dir.join("mysqld.exe");
    if root_exe.is_file() {
        return Some(root_exe);
    }
    None
}

pub fn find_apache_installation(
    root: &Path,
    preferred: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let base = root.join("bin").join("apache");
    if let Some(pref) = preferred {
        let candidate = base.join(pref);
        if candidate.is_dir() && apache_httpd_exe(&candidate).is_some() {
            return Ok((pref.to_string(), candidate));
        }
    }
    if let Ok(entries) = fs::read_dir(&base) {
        let mut dirs: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.is_dir() && apache_httpd_exe(&p).is_some() {
                    Some((e.file_name().to_string_lossy().to_string(), p))
                } else {
                    None
                }
            })
            .collect();
        dirs.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some(first) = dirs.into_iter().next() {
            return Ok(first);
        }
    }
    Err(format!(
        "No Apache binary (httpd.exe) found in {}. Place an Apache distribution there or install one from Security & Updates.",
        base.display()
    ))
}

pub fn find_mysql_installation(
    root: &Path,
    preferred: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let base = root.join("bin").join("mysql");
    if let Some(pref) = preferred {
        let candidate = base.join(pref);
        if candidate.is_dir() && mysql_mysqld_exe(&candidate).is_some() {
            return Ok((pref.to_string(), candidate));
        }
    }
    if let Ok(entries) = fs::read_dir(&base) {
        let mut dirs: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.is_dir() && mysql_mysqld_exe(&p).is_some() {
                    Some((e.file_name().to_string_lossy().to_string(), p))
                } else {
                    None
                }
            })
            .collect();
        dirs.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some(first) = dirs.into_iter().next() {
            return Ok(first);
        }
    }
    Err(format!(
        "No MySQL binary (mysqld.exe) found in {}. Place a MySQL distribution there or install one from Security & Updates.",
        base.display()
    ))
}

/// Generates Brixel's managed Apache configuration file (`etc/apache2/brixel-httpd.conf`).
pub fn generate_brixel_httpd_conf(cfg: &BrixelConfig, apache_dir: &Path) -> Result<PathBuf, String> {
    let root = Path::new(&cfg.root_path);
    let conf_path = root.join("etc").join("apache2").join("brixel-httpd.conf");
    let srvroot = to_apache_slash_path(apache_dir);
    let root_slash = to_apache_slash_path(root);
    let doc_root = to_apache_slash_path(&effective_projects_dir(cfg));

    let modules = [
        ("access_compat_module", "modules/mod_access_compat.so"),
        ("actions_module", "modules/mod_actions.so"),
        ("alias_module", "modules/mod_alias.so"),
        ("allowmethods_module", "modules/mod_allowmethods.so"),
        ("auth_basic_module", "modules/mod_auth_basic.so"),
        ("authn_core_module", "modules/mod_authn_core.so"),
        ("authn_file_module", "modules/mod_authn_file.so"),
        ("authz_core_module", "modules/mod_authz_core.so"),
        ("authz_groupfile_module", "modules/mod_authz_groupfile.so"),
        ("authz_host_module", "modules/mod_authz_host.so"),
        ("authz_user_module", "modules/mod_authz_user.so"),
        ("autoindex_module", "modules/mod_autoindex.so"),
        ("dir_module", "modules/mod_dir.so"),
        ("env_module", "modules/mod_env.so"),
        ("headers_module", "modules/mod_headers.so"),
        ("include_module", "modules/mod_include.so"),
        ("log_config_module", "modules/mod_log_config.so"),
        ("mime_module", "modules/mod_mime.so"),
        ("negotiation_module", "modules/mod_negotiation.so"),
        ("rewrite_module", "modules/mod_rewrite.so"),
        ("setenvif_module", "modules/mod_setenvif.so"),
    ];

    let mut load_modules = String::new();
    for (mod_name, rel_path) in modules {
        if apache_dir.join(rel_path).is_file() {
            load_modules.push_str(&format!("LoadModule {mod_name} \"{rel_path}\"\n"));
        }
    }

    let mime_types_line = if apache_dir.join("conf").join("mime.types").is_file() {
        "    TypesConfig conf/mime.types\n"
    } else {
        ""
    };

    let content = format!(
        r#"# Auto-generated by Brixel - Do not edit manually
Define SRVROOT "{srvroot}"
ServerRoot "${{SRVROOT}}"
Listen {port}
ServerName localhost:{port}
PidFile "{root_slash}/tmp/apache.pid"
ErrorLog "{root_slash}/tmp/apache-error.log"
LogLevel warn

{load_modules}

<IfModule dir_module>
    DirectoryIndex index.php index.html index.htm
</IfModule>

<IfModule mime_module>
{mime_types_line}    AddType application/x-compress .Z
    AddType application/x-gzip .gz .tgz
</IfModule>

<IfModule log_config_module>
    LogFormat "%h %l %u %t \"%r\" %>s %b" common
    CustomLog "{root_slash}/tmp/apache-access.log" common
</IfModule>

DocumentRoot "{doc_root}"
<Directory "{doc_root}">
    Options Indexes FollowSymLinks
    AllowOverride All
    Require all granted
</Directory>

<Files ".ht*">
    Require all denied
</Files>

IncludeOptional "{root_slash}/etc/apache2/mod_php.conf"
IncludeOptional "{root_slash}/etc/apache2/sites-enabled/*.conf"
"#,
        port = cfg.apache_port
    );

    atomic_write_file(&conf_path, content.as_bytes())?;
    Ok(conf_path)
}

/// Runs `httpd.exe -t -f <conf_path>` to validate Apache configuration syntax.
pub fn test_apache_config(httpd_exe: &Path, conf_path: &Path) -> Result<(), String> {
    let mut cmd = Command::new(httpd_exe);
    cmd.arg("-t").arg("-f").arg(conf_path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute httpd.exe -t: {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        Err(if detail.is_empty() {
            "httpd.exe -t failed with an unknown syntax error.".to_string()
        } else {
            detail
        })
    }
}


export type ServiceKind = "apache" | "mysql";
export type ServiceState = "running" | "stopped" | "error" | "port_in_use";

export interface LinkedProject {
  name: string;
  path: string;
  domain: string | null;
}

export interface BrixelConfig {
  root_path: string;
  projects_dir: string | null;
  linked_projects: LinkedProject[];
  active_php_version: string | null;
  active_apache_version: string | null;
  active_mysql_version: string | null;
  apache_port: number;
  apache_ssl_port: number;
  mysql_port: number;
  manifest_url: string | null;
  auto_apply_same_branch_security_patches: boolean;
  skipped_php_versions: string[];
  remind_later_until: number | null;
  auto_update_hosts: boolean;
  first_launch_completed: boolean;
}

export interface DirectoryLayoutStatus {
  root_path: string;
  bin_apache: string;
  bin_mysql: string;
  bin_nginx: string;
  bin_php: string;
  active_php_junction: string;
  data_dir: string;
  sites_enabled: string;
  mod_php_conf: string;
  ssl_dir: string;
  tmp_dir: string;
  www_dir: string;
  effective_projects_dir: string;
}

export interface ServiceStatus {
  service: ServiceKind;
  name: string;
  status: ServiceState;
  pid: number | null;
  port: number;
  version: string | null;
  executable_found: boolean;
  error_message: string | null;
  started_at: string | null;
}

export interface LogEntry {
  timestamp: string;
  service: string;
  level: string;
  message: string;
}

export interface PhpInstallation {
  folder_name: string;
  path: string;
  version: string;
  branch: string;
  vs_build: string | null;
  arch: string | null;
  has_php_exe: boolean;
  has_apache_dll: boolean;
  is_active: boolean;
  is_cli_active: boolean;
  compatible_with_apache: boolean;
  compatibility_note: string | null;
}

export interface BinaryInstallation {
  folder_name: string;
  path: string;
  version: string;
  vs_build: string | null;
  arch: string | null;
  is_active: boolean;
}

export interface InstalledVersionsInventory {
  php: PhpInstallation[];
  apache: BinaryInstallation[];
  mysql: BinaryInstallation[];
  cli_junction_target: string | null;
}

export interface ProjectVhost {
  name: string;
  domain: string;
  project_path: string;
  document_root: string;
  is_public_root: boolean;
  is_linked: boolean;
  conf_path: string;
  hosts_synced: boolean;
  collision_warning: string | null;
  exists_on_disk: boolean;
}

export interface VhostSyncResult {
  projects: ProjectVhost[];
  removed_stale_confs: string[];
  apache_validated: boolean;
  validation_message: string | null;
}

export interface PhpInfoEntry {
  key: string;
  value: string;
}

export interface PhpInfoSection {
  section: string;
  entries: PhpInfoEntry[];
}

export interface PhpInfoResult {
  version: string;
  php_path: string;
  modules: string[];
  sections: PhpInfoSection[];
}

export interface PhpIniSettings {
  ini_path: string;
  memory_limit: string;
  upload_max_filesize: string;
  post_max_size: string;
  max_execution_time: string;
  display_errors: string;
  date_timezone: string;
  session_upload_progress_enabled: string;
}

export interface PhpExtension {
  name: string;
  dll_name: string;
  enabled: boolean;
}

export type SecuritySeverity =
  | "patched"
  | "security_patch_available"
  | "critical_cve"
  | "end_of_life"
  | "unknown";

export interface UpstreamBranchInfo {
  branch: string;
  latest_version: string;
  secure_minimum: string | null;
  support_state: string;
  eol_date: string | null;
}

export interface CveAdvisory {
  id: string;
  severity: string;
  branch: string | null;
  affected_below: string;
  summary: string;
}

export interface UpgradeRecommendation {
  kind: string;
  target_version: string;
  target_branch: string;
  target_folder: string;
  download_url: string | null;
  sha256: string | null;
  vs_build: string | null;
  arch: string | null;
  apache_compatible: boolean;
  compatibility_notes: string[];
  enabled_extensions_count: number;
  is_same_branch: boolean;
}

export interface InstalledPhpSecurityStatus {
  folder_name: string;
  current_version: string;
  branch: string;
  is_active: boolean;
  severity: SecuritySeverity;
  status_label: string;
  matching_cves: CveAdvisory[];
  primary_recommendation: UpgradeRecommendation | null;
  secondary_recommendation: UpgradeRecommendation | null;
  eol_date: string | null;
}

export interface ServiceBinaryUpdateStatus {
  service: string;
  current_version: string | null;
  latest_version: string;
  update_available: boolean;
  download_url: string;
  sha256: string;
  target_folder: string;
  advisory: string | null;
}

export interface SecurityAuditReport {
  checked_at: string;
  php_watch_reachable: boolean;
  php_watch_error: string | null;
  manifest_loaded: boolean;
  manifest_error: string | null;
  upstream_branches: UpstreamBranchInfo[];
  php_statuses: InstalledPhpSecurityStatus[];
  apache_updates: ServiceBinaryUpdateStatus[];
  mysql_updates: ServiceBinaryUpdateStatus[];
  should_prompt_modal: boolean;
  auto_patch_candidate: UpgradeRecommendation | null;
}

export interface DownloadProgressEvent {
  package_name: string;
  stage: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
  message: string;
}

export interface AppUpdateCheckResult {
  update_available: boolean;
  current_version: string;
  latest_version: string | null;
  notes: string | null;
  error: string | null;
}

export interface RuntimeMeta {
  app_version: string;
  local_ip: string;
  has_ssl_certs: boolean;
  root_label: string;
}

export interface StackSetupStatus {
  has_apache: boolean;
  has_php: boolean;
  has_mysql: boolean;
  is_complete: boolean;
  detected_laragon_bin: string | null;
}

export interface StackInstallProgress {
  step: number;
  total_steps: number;
  stage: string;
  percent: number;
  message: string;
}

export interface StackInstallProgressEvent {
  phase: string; // "resolving" | "downloading" | "verifying" | "extracting" | "configuring" | "complete" | "error"
  step: number;
  total_steps: number;
  label: string;
  package: string | null;
  percent: number | null;
  downloaded_bytes: number;
  total_bytes: number | null;
}

export interface FirstRunStatus {
  needs_setup: boolean;
  dismissed: boolean;
  root_path: string;
  apache_found: boolean;
  php_found: boolean;
  mysql_found: boolean;
  missing_components: string[];
  laragon_bin: string | null;
}

export interface StackInstallSummary {
  root_path: string;
  apache_folder: string;
  php_folder: string;
  mysql_folder: string;
  source: string;
}


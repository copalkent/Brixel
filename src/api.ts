import { invoke } from "@tauri-apps/api/core";
import type {
  AppUpdateCheckResult,
  BrixelConfig,
  DirectoryLayoutStatus,
  FirstRunStatus,
  InstalledVersionsInventory,
  LogEntry,
  PhpExtension,
  PhpInfoResult,
  PhpIniSettings,
  ProjectVhost,
  RuntimeMeta,
  SecurityAuditReport,
  ServiceKind,
  ServiceStatus,
  StackInstallSummary,
  VhostSyncResult,
} from "./types";

export const api = {
  getConfig: () => invoke<BrixelConfig>("get_config"),
  getDirectoryLayout: () => invoke<DirectoryLayoutStatus>("get_directory_layout"),

  updateSettings: (payload: {
    rootPath?: string | null;
    projectsDir?: string | null;
    apachePort: number;
    apacheSslPort: number;
    mysqlPort: number;
    manifestUrl: string | null;
    autoApplySameBranchSecurityPatches: boolean;
    autoUpdateHosts: boolean;
    firstLaunchCompleted?: boolean;
  }) =>
    invoke<BrixelConfig>("update_settings", {
      rootPath: payload.rootPath ?? null,
      projectsDir: payload.projectsDir ?? null,
      apachePort: payload.apachePort,
      apacheSslPort: payload.apacheSslPort,
      mysqlPort: payload.mysqlPort,
      manifestUrl: payload.manifestUrl,
      autoApplySameBranchSecurityPatches: payload.autoApplySameBranchSecurityPatches,
      autoUpdateHosts: payload.autoUpdateHosts,
      firstLaunchCompleted: payload.firstLaunchCompleted ?? null,
    }),

  setProjectsDirectory: (path: string) =>
    invoke<BrixelConfig>("set_projects_directory", { path }),

  getServicesStatus: () => invoke<ServiceStatus[]>("get_services_status"),
  startService: (service: ServiceKind) => invoke<ServiceStatus>("start_service", { service }),
  stopService: (service: ServiceKind) => invoke<ServiceStatus>("stop_service", { service }),
  restartService: (service: ServiceKind) => invoke<ServiceStatus>("restart_service", { service }),
  startAllServices: () => invoke<ServiceStatus[]>("start_all_services"),
  stopAllServices: () => invoke<ServiceStatus[]>("stop_all_services"),

  getServiceLogs: () => invoke<LogEntry[]>("get_service_logs"),
  clearServiceLogs: () => invoke<void>("clear_service_logs"),

  listInstalledVersions: () => invoke<InstalledVersionsInventory>("list_installed_versions"),
  switchPhp: (folderName: string) => invoke<string>("switch_php", { folderName }),
  switchApacheOrMysqlVersion: (service: ServiceKind, folderName: string) =>
    invoke<string>("switch_apache_or_mysql_version", { service, folderName }),

  listProjects: () => invoke<ProjectVhost[]>("list_projects"),
  syncVirtualHosts: () => invoke<VhostSyncResult>("sync_virtual_hosts"),
  addLinkedProject: (name: string, path: string, domain: string | null) =>
    invoke<VhostSyncResult>("add_linked_project", { name, path, domain }),
  removeLinkedProject: (path: string) =>
    invoke<VhostSyncResult>("remove_linked_project", { path }),
  syncHostsFile: () => invoke<string>("sync_hosts_file"),

  getPhpInfo: () => invoke<PhpInfoResult>("get_php_info"),
  getPhpIniSettings: () => invoke<PhpIniSettings>("get_php_ini_settings"),
  savePhpIniSettings: (settings: PhpIniSettings) =>
    invoke<PhpIniSettings>("save_php_ini_settings", { settings }),
  getPhpExtensions: () => invoke<PhpExtension[]>("get_php_extensions"),
  setPhpExtension: (name: string, enable: boolean) =>
    invoke<PhpExtension[]>("set_php_extension", { name, enable }),

  runSecurityAudit: () => invoke<SecurityAuditReport>("run_security_audit"),
  installVerifiedPackage: (payload: {
    kind: "php" | "apache" | "mysql";
    targetFolder: string;
    downloadUrl: string;
    sha256: string;
    switchAfterInstall: boolean;
  }) => invoke<string>("install_verified_package", payload),
  skipPhpVersion: (version: string) => invoke<BrixelConfig>("skip_php_version", { version }),
  snoozeSecurityPrompt: (hours: number) => invoke<BrixelConfig>("snooze_security_prompt", { hours }),
  checkAppUpdate: () => invoke<AppUpdateCheckResult>("check_app_update"),
  getRuntimeMeta: () => invoke<RuntimeMeta>("get_runtime_meta"),
  setWindowTitle: (title: string) => invoke<void>("set_window_title", { title }),
  getBrixelHostsEntries: () => invoke<string[]>("get_brixel_hosts_entries"),
  openTerminalWithPhp: () => invoke<void>("open_terminal_with_php"),

  getFirstRunStatus: () => invoke<FirstRunStatus>("get_first_run_status"),
  installDefaultStack: () => invoke<StackInstallSummary>("install_default_stack_cmd"),
  importFromLaragon: (laragonBin?: string | null) =>
    invoke<StackInstallSummary>("import_from_laragon_cmd", {
      laragonBin: laragonBin ?? null,
    }),
  dismissFirstRunSetup: () => invoke<BrixelConfig>("dismiss_first_run_setup"),
};


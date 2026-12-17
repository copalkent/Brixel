import React from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import {
  ChevronDown,
  Copy,
  Database,
  ExternalLink,
  Folder,
  FolderOpen,
  Globe,
  HelpCircle,
  Lock,
  Minus,
  Play,
  Settings,
  Square,
  Terminal,
  X,
} from "lucide-react";
import { api } from "./api";
import brixelLogo from "./assets/brixel-logo.png";
import { FirstRunSetup } from "./components/FirstRunSetup";
import { HostsModal } from "./components/HostsModal";
import { LogDrawer } from "./components/LogDrawer";
import { PhpModal } from "./components/PhpModal";
import { ProjectsHostsModal } from "./components/ProjectsHostsModal";
import { SecurityUpdatesModal } from "./components/SecurityUpdatesModal";
import { SettingsModal } from "./components/SettingsModal";
import { Badge } from "./components/ui/badge";
import { Button } from "./components/ui/button";
import { Card } from "./components/ui/card";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./components/ui/dropdown-menu";
import { Separator } from "./components/ui/separator";
import { Switch } from "./components/ui/switch";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "./components/ui/tooltip";
import type {
  AppUpdateCheckResult,
  BrixelConfig,
  DirectoryLayoutStatus,
  DownloadProgressEvent,
  FirstRunStatus,
  InstalledVersionsInventory,
  LogEntry,
  ProjectVhost,
  RuntimeMeta,
  SecurityAuditReport,
  ServiceKind,
  ServiceStatus,
  StackInstallProgressEvent,
  UpgradeRecommendation,
} from "./types";
import "./App.css";

type ActiveModal = null | "php" | "projects" | "security" | "settings" | "hosts";
type ResizeDir =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

export function App() {
  const [config, setConfig] = React.useState<BrixelConfig | null>(null);
  const [layout, setLayout] = React.useState<DirectoryLayoutStatus | null>(null);
  const [meta, setMeta] = React.useState<RuntimeMeta | null>(null);
  const [services, setServices] = React.useState<ServiceStatus[]>([]);
  const [inventory, setInventory] = React.useState<InstalledVersionsInventory | null>(null);
  const [projects, setProjects] = React.useState<ProjectVhost[]>([]);
  const [logs, setLogs] = React.useState<LogEntry[]>([]);
  const [audit, setAudit] = React.useState<SecurityAuditReport | null>(null);
  const [appUpdate, setAppUpdate] = React.useState<AppUpdateCheckResult | null>(null);
  const [progress, setProgress] = React.useState<DownloadProgressEvent | null>(null);

  const [isMaximized, setIsMaximized] = React.useState(false);
  const [activeModal, setActiveModal] = React.useState<ActiveModal>(null);
  const [phpModalTab, setPhpModalTab] = React.useState<
    "versions" | "settings" | "extensions" | "info"
  >("versions");
  const [showLogs, setShowLogs] = React.useState(false);
  const [busyService, setBusyService] = React.useState<string | null>(null);
  const [checkingSecurity, setCheckingSecurity] = React.useState(false);
  const [installingPkg, setInstallingPkg] = React.useState(false);

  const [firstRunStatus, setFirstRunStatus] = React.useState<FirstRunStatus | null>(null);
  const [setupMode, setSetupMode] = React.useState<null | "first-run" | "manual">(null);
  const [stackProgress, setStackProgress] = React.useState<StackInstallProgressEvent | null>(
    null
  );
  const [stackBusy, setStackBusy] = React.useState(false);
  const [stackError, setStackError] = React.useState<string | null>(null);
  const [stackLastAction, setStackLastAction] = React.useState<
    "install" | null
  >(null);
  // Session-only guard: set when the user explicitly clicks "Not Now" so the
  // First-Run Setup dialog does not immediately re-open during this session.
  const setupDismissedRef = React.useRef(false);

  const [toast, setToast] = React.useState<{ type: "success" | "error"; msg: string } | null>(
    null
  );

  const notify = React.useCallback((type: "success" | "error", msg: string) => {
    setToast({ type, msg });
  }, []);

  React.useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 4500);
    return () => clearTimeout(t);
  }, [toast]);

  React.useEffect(() => {
    const win = getCurrentWindow();
    win.isMaximized().then(setIsMaximized).catch(() => {});
    const unlistenResize = win.onResized(() => {
      win.isMaximized().then(setIsMaximized).catch(() => {});
    });
    return () => {
      unlistenResize.then((fn) => fn());
    };
  }, []);

  const refreshCoreState = React.useCallback(async () => {
    try {
      const [cfg, lay, mta, svcs, inv, projs, initialLogs] = await Promise.all([
        api.getConfig(),
        api.getDirectoryLayout(),
        api.getRuntimeMeta(),
        api.getServicesStatus(),
        api.listInstalledVersions(),
        api.listProjects(),
        api.getServiceLogs(),
      ]);
      setConfig(cfg);
      setLayout(lay);
      setMeta(mta);
      setServices(svcs);
      setInventory(inv);
      setProjects(projs);
      setLogs(initialLogs);
    } catch (err) {
      notify("error", String(err));
    }
  }, [notify]);

  const refreshFirstRunStatus = React.useCallback(async (opts?: { autoOpen?: boolean }) => {
    try {
      const st = await api.getFirstRunStatus();
      setFirstRunStatus(st);
      // Auto-open whenever any required binary is missing, regardless of
      // `first_launch_completed`; only a manual "Not Now" suppresses it for this session.
      if (opts?.autoOpen !== false && st.needs_setup && !setupDismissedRef.current) {
        setSetupMode("first-run");
      }
      return st;
    } catch {
      return null;
    }
  }, []);

  const handleRunSecurityAudit = React.useCallback(
    async (openModalIfFlagged: boolean) => {
      setCheckingSecurity(true);
      try {
        const res = await api.runSecurityAudit();
        setAudit(res);
        if (openModalIfFlagged && res.should_prompt_modal) {
          setActiveModal("security");
        }
        await refreshCoreState();
      } catch (err) {
        notify("error", String(err));
      } finally {
        setCheckingSecurity(false);
      }
    },
    [notify, refreshCoreState]
  );

  React.useEffect(() => {
    refreshCoreState();
    refreshFirstRunStatus();
    handleRunSecurityAudit(true);

    const unlistenLog = listen<LogEntry>("service-log", (event) => {
      setLogs((prev) => [...prev.slice(-499), event.payload]);
    });
    const unlistenVhosts = listen("vhosts-updated", () => {
      api.listProjects().then(setProjects).catch(() => {});
    });
    const unlistenServices = listen("services-changed", () => {
      api.getServicesStatus().then(setServices).catch(() => {});
    });
    const unlistenProgress = listen<DownloadProgressEvent>("download-progress", (event) => {
      setProgress(event.payload);
      if (event.payload.stage === "complete" || event.payload.stage === "error") {
        setTimeout(() => setProgress(null), 3500);
      }
    });
    const unlistenStack = listen<StackInstallProgressEvent>("stack-install-progress", (event) => {
      setStackProgress(event.payload);
    });

    const interval = setInterval(() => {
      api.getServicesStatus().then(setServices).catch(() => {});
    }, 3000);

    return () => {
      clearInterval(interval);
      unlistenLog.then((fn) => fn());
      unlistenVhosts.then((fn) => fn());
      unlistenServices.then((fn) => fn());
      unlistenProgress.then((fn) => fn());
      unlistenStack.then((fn) => fn());
    };
  }, [refreshCoreState, refreshFirstRunStatus, handleRunSecurityAudit]);

  const activePhp = inventory?.php.find((p) => p.is_active) || inventory?.php[0] || null;
  const effectiveProjectsDir =
    layout?.effective_projects_dir || (config ? `${config.root_path}\\www` : "");

  React.useEffect(() => {
    if (!config || !meta) return;
    const phpPart = activePhp
      ? `php-${activePhp.version} [${activePhp.has_apache_dll ? "TS" : "NTS"}]`
      : "php-none";
    const title = `Brixel v${meta.app_version} • ${phpPart} • ${meta.local_ip} • ${effectiveProjectsDir}`;
    api.setWindowTitle(title).catch(() => {});
  }, [config, meta, activePhp, effectiveProjectsDir]);

  const startResize = (dir: ResizeDir) => (e: React.MouseEvent) => {
    if (isMaximized) return;
    e.preventDefault();
    getCurrentWindow().startResizeDragging(dir).catch(() => {});
  };

  const handleHeaderDoubleClick = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;
    getCurrentWindow().toggleMaximize().catch(() => {});
  };

  const handleToggleService = async (kind: ServiceKind, isRunning: boolean) => {
    setBusyService(kind);
    try {
      if (isRunning) {
        await api.stopService(kind);
      } else {
        await api.startService(kind);
      }
      await refreshCoreState();
    } catch (err) {
      notify("error", String(err));
      await refreshCoreState();
    } finally {
      setBusyService(null);
    }
  };

  const handleReloadApache = async () => {
    setBusyService("apache");
    try {
      await api.syncVirtualHosts();
      await api.restartService("apache");
      await refreshCoreState();
      notify("success", "Apache configuration validated (httpd.exe -t) and reloaded.");
    } catch (err) {
      notify("error", String(err));
      await refreshCoreState();
    } finally {
      setBusyService(null);
    }
  };

  const apacheSvc = services.find((s) => s.service === "apache");
  const mysqlSvc = services.find((s) => s.service === "mysql");
  const anyRunning = services.some((s) => s.status === "running");

  const apacheRunning = apacheSvc?.status === "running";
  const mysqlRunning = mysqlSvc?.status === "running";
  const apacheFound = apacheSvc?.executable_found ?? false;
  const mysqlFound = mysqlSvc?.executable_found ?? false;

  // Required binaries: Apache httpd.exe, MySQL mysqld.exe, and PHP php.exe.
  const setupComplete = Boolean(activePhp && apacheFound && mysqlFound);

  const openSetupDialog = React.useCallback(
    async (mode: "first-run" | "manual" = "first-run") => {
      setStackError(null);
      const st = await refreshFirstRunStatus({ autoOpen: false });
      if (st) {
        setSetupMode(mode);
      }
    },
    [refreshFirstRunStatus]
  );

  const handleStartAll = async () => {
    if (!setupComplete) {
      await openSetupDialog("first-run");
      return;
    }
    setBusyService("all");
    try {
      await api.startAllServices();
    } catch (err) {
      notify("error", String(err));
    } finally {
      await refreshCoreState();
      setBusyService(null);
    }
  };

  const handleStopAll = async () => {
    setBusyService("all");
    try {
      await api.stopAllServices();
    } catch (err) {
      notify("error", String(err));
    } finally {
      await refreshCoreState();
      setBusyService(null);
    }
  };

  const handleInstallDefaultStack = async () => {
    setStackBusy(true);
    setStackError(null);
    setStackLastAction("install");
    setStackProgress(null);
    try {
      const summary = await api.installDefaultStack();
      await refreshCoreState();
      const st = await refreshFirstRunStatus({ autoOpen: false });
      if (st && !st.needs_setup) {
        setSetupMode(null);
      }
      notify(
        "success",
        `Installed ${summary.php_folder ?? "PHP"}, ${summary.apache_folder ?? "Apache"}, ${summary.mysql_folder ?? "MySQL"}.`
      );
    } catch (err) {
      setStackError(String(err));
    } finally {
      setStackBusy(false);
    }
  };

  const handleSaveManifestUrl = async (url: string) => {
    const updated = await api.updateSettings({
      rootPath: config?.root_path ?? null,
      projectsDir: config?.projects_dir ?? null,
      apachePort: config?.apache_port ?? 80,
      apacheSslPort: config?.apache_ssl_port ?? 443,
      mysqlPort: config?.mysql_port ?? 3306,
      manifestUrl: url,
      autoApplySameBranchSecurityPatches:
        config?.auto_apply_same_branch_security_patches ?? false,
      autoUpdateHosts: config?.auto_update_hosts ?? true,
    });
    setConfig(updated);
    setStackError(null);
    await refreshFirstRunStatus({ autoOpen: false });
    notify("success", "Manifest URL saved to brixel.config.json.");
  };

  const handleOpenBinFolder = async () => {
    const root = firstRunStatus?.root_path || config?.root_path || "C:\\Brixel";
    const binPath = `${root}\\bin`;
    try {
      await openPath(binPath);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleRescanSetup = async () => {
    await refreshCoreState();
    const st = await refreshFirstRunStatus({ autoOpen: false });
    if (st && !st.needs_setup) {
      setSetupMode(null);
      notify("success", "All required binaries detected.");
    }
  };

  const handleSwitchPhp = async (folderName: string) => {
    try {
      const msg = await api.switchPhp(folderName);
      await refreshCoreState();
      notify("success", msg);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleSwitchServiceVersion = async (service: ServiceKind, folderName: string) => {
    try {
      const msg = await api.switchApacheOrMysqlVersion(service, folderName);
      await refreshCoreState();
      notify("success", msg);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleSelectProjectsDir = async (path: string) => {
    try {
      await api.setProjectsDirectory(path);
      await api.syncVirtualHosts();
      await refreshCoreState();
      notify("success", `Projects directory: ${path}`);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handlePickProjectsDir = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Projects Directory",
    });
    if (typeof selected === "string" && selected) {
      await handleSelectProjectsDir(selected);
    }
  };

  const handleOpenFolder = async (folderPath: string) => {
    try {
      await openPath(folderPath);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleOpenTerminal = async () => {
    try {
      await api.openTerminalWithPhp();
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleInstallPhpRec = async (rec: UpgradeRecommendation, switchAfter: boolean) => {
    if (!rec.download_url || !rec.sha256) {
      notify("error", "No verified manifest download URL + SHA-256 configured for this version.");
      return;
    }
    setInstallingPkg(true);
    try {
      const msg = await api.installVerifiedPackage({
        kind: "php",
        targetFolder: rec.target_folder,
        downloadUrl: rec.download_url,
        sha256: rec.sha256,
        switchAfterInstall: switchAfter,
      });
      notify("success", msg);
      await handleRunSecurityAudit(false);
    } catch (err) {
      notify("error", String(err));
    } finally {
      setInstallingPkg(false);
    }
  };

  const handleInstallBinary = async (
    kind: "apache" | "mysql",
    folder: string,
    url: string,
    sha256: string
  ) => {
    setInstallingPkg(true);
    try {
      const msg = await api.installVerifiedPackage({
        kind,
        targetFolder: folder,
        downloadUrl: url,
        sha256,
        switchAfterInstall: false,
      });
      notify("success", msg);
      await handleRunSecurityAudit(false);
    } catch (err) {
      notify("error", String(err));
    } finally {
      setInstallingPkg(false);
    }
  };

  if (!config) {
    return (
      <div className="flex h-screen w-screen items-center justify-center border border-[#27272a] bg-[#09090b] text-xs text-[#a1a1aa]">
        Loading Brixel...
      </div>
    );
  }

  const activeApacheVer =
    inventory?.apache.find((a) => a.is_active)?.version || apacheSvc?.version || null;
  const activeMysqlVer =
    inventory?.mysql.find((m) => m.is_active)?.version || mysqlSvc?.version || null;
  const activeMysqlFolder =
    inventory?.mysql.find((m) => m.is_active)?.folder_name || null;

  const activePhpSec = audit?.php_statuses.find((s) => s.folder_name === activePhp?.folder_name);
  const hasCriticalSecurity = Boolean(
    audit?.php_statuses.some((s) => s.severity === "critical_cve" || s.severity === "end_of_life")
  );
  const hasPatchOrAppUpdate = Boolean(
    audit?.php_statuses.some((s) =>
      ["critical_cve", "security_patch_available", "end_of_life"].includes(s.severity)
    ) || appUpdate?.update_available
  );

  const portSuffix = config.apache_port === 80 ? "" : `:${config.apache_port}`;

  return (
    <TooltipProvider delayDuration={300}>
      <div
        className={`relative flex h-screen w-screen flex-col overflow-hidden bg-[#09090b] text-[#fafafa] select-none ${
          isMaximized ? "rounded-none border-0" : "border border-[#27272a]"
        }`}
      >
        {/* Invisible 4px Edge & 8px Corner Resize Handles */}
        {!isMaximized && (
          <>
            <div onMouseDown={startResize("North")} className="absolute inset-x-2 top-0 z-40 h-1 cursor-n-resize" />
            <div onMouseDown={startResize("South")} className="absolute inset-x-2 bottom-0 z-40 h-1 cursor-s-resize" />
            <div onMouseDown={startResize("West")} className="absolute inset-y-2 left-0 z-40 w-1 cursor-w-resize" />
            <div onMouseDown={startResize("East")} className="absolute inset-y-2 right-0 z-40 w-1 cursor-e-resize" />
            <div onMouseDown={startResize("NorthWest")} className="absolute left-0 top-0 z-50 h-2 w-2 cursor-nw-resize" />
            <div onMouseDown={startResize("NorthEast")} className="absolute right-0 top-0 z-50 h-2 w-2 cursor-ne-resize" />
            <div onMouseDown={startResize("SouthWest")} className="absolute bottom-0 left-0 z-50 h-2 w-2 cursor-sw-resize" />
            <div onMouseDown={startResize("SouthEast")} className="absolute bottom-0 right-0 z-50 h-2 w-2 cursor-se-resize" />
          </>
        )}

        {/* A. Unified Top Title & Utility Bar (40px) */}
        <header
          data-tauri-drag-region
          onDoubleClick={handleHeaderDoubleClick}
          className="flex h-[40px] shrink-0 items-center justify-between gap-2 border-b border-[#27272a] bg-[#0f0f12] px-3"
        >
          {/* Left: Brixel icon + Menu + Status Badge */}
          <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2">
            <img
              data-tauri-drag-region
              src={brixelLogo}
              alt="Brixel"
              className="h-5 w-5 shrink-0 rounded-sm object-contain"
            />

            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="xs" className="h-6 px-2 text-xs text-[#fafafa]">
                  Menu
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start">
                <DropdownMenuItem onClick={anyRunning ? handleStopAll : handleStartAll}>
                  {anyRunning ? "Stop All" : "Start All"}
                </DropdownMenuItem>
                <DropdownMenuSeparator />

                <DropdownMenuSub>
                  <DropdownMenuSubTrigger>Projects (.test)</DropdownMenuSubTrigger>
                  <DropdownMenuSubContent>
                    {projects.length === 0 ? (
                      <DropdownMenuItem disabled>No projects detected</DropdownMenuItem>
                    ) : (
                      projects.map((p) => (
                        <DropdownMenuItem
                          key={p.project_path}
                          onClick={() => openUrl(`http://${p.domain}${portSuffix}`)}
                          className="font-mono text-[11px]"
                        >
                          {p.domain}
                        </DropdownMenuItem>
                      ))
                    )}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem onClick={handlePickProjectsDir}>
                      Pick Projects Folder...
                    </DropdownMenuItem>
                  </DropdownMenuSubContent>
                </DropdownMenuSub>

                <DropdownMenuSub>
                  <DropdownMenuSubTrigger>PHP</DropdownMenuSubTrigger>
                  <DropdownMenuSubContent>
                    {inventory?.php.length ? (
                      inventory.php.map((php) => (
                        <DropdownMenuItem
                          key={php.folder_name}
                          checked={php.is_active}
                          onClick={() => handleSwitchPhp(php.folder_name)}
                          className="font-mono text-[11px]"
                        >
                          php-{php.version} ({php.vs_build || "vs?"})
                        </DropdownMenuItem>
                      ))
                    ) : (
                      <DropdownMenuItem disabled>No PHP installed</DropdownMenuItem>
                    )}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      onClick={() => {
                        setPhpModalTab("settings");
                        setActiveModal("php");
                      }}
                    >
                      php.ini
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onClick={() => {
                        setPhpModalTab("extensions");
                        setActiveModal("php");
                      }}
                    >
                      Extensions
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onClick={() => {
                        setPhpModalTab("info");
                        setActiveModal("php");
                      }}
                    >
                      PHP Info
                    </DropdownMenuItem>
                  </DropdownMenuSubContent>
                </DropdownMenuSub>

                <DropdownMenuSub>
                  <DropdownMenuSubTrigger>Apache</DropdownMenuSubTrigger>
                  <DropdownMenuSubContent>
                    {inventory?.apache.length ? (
                      inventory.apache.map((ap) => (
                        <DropdownMenuItem
                          key={ap.folder_name}
                          checked={ap.is_active}
                          onClick={() => handleSwitchServiceVersion("apache", ap.folder_name)}
                          className="font-mono text-[11px]"
                        >
                          {ap.folder_name}
                        </DropdownMenuItem>
                      ))
                    ) : (
                      <DropdownMenuItem disabled>Not installed</DropdownMenuItem>
                    )}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem onClick={() => setActiveModal("projects")}>
                      Virtual Hosts...
                    </DropdownMenuItem>
                    <DropdownMenuItem onClick={handleReloadApache}>
                      Reload Config
                    </DropdownMenuItem>
                  </DropdownMenuSubContent>
                </DropdownMenuSub>

                <DropdownMenuSub>
                  <DropdownMenuSubTrigger>MySQL</DropdownMenuSubTrigger>
                  <DropdownMenuSubContent>
                    {inventory?.mysql.length ? (
                      inventory.mysql.map((my) => (
                        <DropdownMenuItem
                          key={my.folder_name}
                          checked={my.is_active}
                          onClick={() => handleSwitchServiceVersion("mysql", my.folder_name)}
                          className="font-mono text-[11px]"
                        >
                          {my.folder_name}
                        </DropdownMenuItem>
                      ))
                    ) : (
                      <DropdownMenuItem disabled>Not installed</DropdownMenuItem>
                    )}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      onClick={() => {
                        const target = activeMysqlFolder
                          ? `${layout?.data_dir || `${config.root_path}\\data`}\\${activeMysqlFolder}`
                          : layout?.data_dir || `${config.root_path}\\data`;
                        handleOpenFolder(target);
                      }}
                    >
                      Open Data Folder
                    </DropdownMenuItem>
                  </DropdownMenuSubContent>
                </DropdownMenuSub>

                <DropdownMenuSeparator />
                <DropdownMenuItem onClick={() => setActiveModal("security")}>
                  Security & Updates...
                </DropdownMenuItem>
                <DropdownMenuItem onClick={() => setActiveModal("settings")}>
                  Settings...
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>

            {!activePhp || !apacheFound || !mysqlFound ? (
              <button type="button" onClick={() => openSetupDialog("first-run")}>
                <Badge variant="warning">Setup Needed</Badge>
              </button>
            ) : hasPatchOrAppUpdate ? (
              <button type="button" onClick={() => setActiveModal("security")}>
                <Badge variant={hasCriticalSecurity ? "destructive" : "warning"}>
                  Update
                </Badge>
              </button>
            ) : (
              <button type="button" onClick={() => setActiveModal("security")}>
                <Badge variant="outline" className="font-mono">
                  php-{activePhp.version}
                </Badge>
              </button>
            )}
          </div>

          {/* Right: Utilities + Separator + Frameless Window Controls */}
          <div className="flex shrink-0 items-center gap-1">
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => setActiveModal("hosts")}
                  className="font-mono text-xs"
                >
                  h
                </Button>
              </TooltipTrigger>
              <TooltipContent>Hosts File</TooltipContent>
            </Tooltip>

            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant={showLogs ? "secondary" : "ghost"}
                  size="icon"
                  onClick={() => setShowLogs((v) => !v)}
                >
                  <HelpCircle className="h-3.5 w-3.5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Toggle Logs</TooltipContent>
            </Tooltip>

            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => setActiveModal("settings")}
                >
                  <Settings className="h-3.5 w-3.5" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Settings</TooltipContent>
            </Tooltip>

            <Separator orientation="vertical" className="mx-1 h-4" />

            <Button
              variant="ghost"
              size="icon"
              onClick={() => getCurrentWindow().minimize().catch(() => {})}
              title="Minimize"
            >
              <Minus className="h-3.5 w-3.5" />
            </Button>

            <Button
              variant="ghost"
              size="icon"
              onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
              title={isMaximized ? "Restore" : "Maximize"}
            >
              {isMaximized ? <Copy className="h-3 w-3" /> : <Square className="h-3 w-3" />}
            </Button>

            <Button
              variant="ghost"
              size="icon"
              onClick={() => getCurrentWindow().close().catch(() => {})}
              title="Close"
              className="hover:bg-[#ef4444] hover:text-[#fafafa]"
            >
              <X className="h-3.5 w-3.5" />
            </Button>
          </div>
        </header>

        {/* Non-layout-shifting toast */}
        {toast && (
          <div
            className={`fixed right-3 top-12 z-40 flex max-w-[380px] items-center justify-between gap-2 rounded-md border px-3 py-1.5 text-[11px] shadow-xl ${
              toast.type === "error"
                ? "border-[#ef4444]/50 bg-[#0f0f12] text-[#ef4444]"
                : "border-[#22c55e]/50 bg-[#0f0f12] text-[#fafafa]"
            }`}
          >
            <span className="truncate">{toast.msg}</span>
            <button onClick={() => setToast(null)} className="shrink-0 text-[#a1a1aa] hover:text-[#fafafa]">
              <X className="h-3 w-3" />
            </button>
          </div>
        )}

        {/* B. Main Content Area */}
        <main className="flex flex-1 flex-col justify-between gap-3 p-4 overflow-hidden">
          {/* Compact Status Strip */}
          <div className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#0f0f12] px-3 py-1.5 text-[11px]">
            <div className="flex min-w-0 items-center gap-2">
              <span className="shrink-0 font-mono text-[#a1a1aa]">
                {meta?.local_ip || "127.0.0.1"}
              </span>
              <Separator orientation="vertical" className="h-3" />
              <span className="truncate font-mono text-[#fafafa]" title={effectiveProjectsDir}>
                {effectiveProjectsDir}
              </span>
            </div>
            <div className="flex shrink-0 items-center gap-1">
              <Button
                variant="ghost"
                size="icon"
                className="h-5 w-5"
                onClick={() => handleOpenFolder(effectiveProjectsDir)}
                title="Open Projects Folder"
              >
                <FolderOpen className="h-3 w-3" />
              </Button>
              <Button
                variant="outline"
                size="xs"
                className="h-5 px-2 text-[10px]"
                onClick={handlePickProjectsDir}
              >
                Change
              </Button>
            </div>
          </div>

          {/* Services Panel (Card with divide-y) */}
          <Card className="divide-y divide-[#27272a]">
            {/* Apache Row */}
            <div className="grid grid-cols-[44px_1fr_84px_84px] items-center px-3.5 py-2.5 text-xs">
              <Switch
                checked={apacheRunning}
                disabled={!apacheFound || busyService === "apache"}
                onCheckedChange={() => handleToggleService("apache", apacheRunning)}
                aria-label="Toggle Apache"
              />
              <div className="flex min-w-0 items-center gap-2">
                <span className="font-medium text-[#fafafa]">Apache</span>
                {apacheFound ? (
                  <>
                    <span className="truncate font-mono text-[11px] text-[#a1a1aa]">
                      {activeApacheVer || ""}
                    </span>
                    {meta?.has_ssl_certs && (
                      <Lock className="h-3 w-3 shrink-0 text-[#22c55e]" />
                    )}
                  </>
                ) : (
                  <span className="text-[11px] text-[#a1a1aa]">Not installed</span>
                )}
              </div>
              <div>
                <Badge variant="secondary" className="font-mono">
                  {config.apache_port}/{config.apache_ssl_port}
                </Badge>
              </div>
              <div className="text-right">
                {apacheFound ? (
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={handleReloadApache}
                    disabled={busyService === "apache"}
                  >
                    Reload
                  </Button>
                ) : (
                  <Button
                    variant="link"
                    size="xs"
                    onClick={() => openSetupDialog("first-run")}
                    className="text-[#f59e0b]"
                  >
                    Install
                  </Button>
                )}
              </div>
            </div>

            {/* MySQL Row */}
            <div className="grid grid-cols-[44px_1fr_84px_84px] items-center px-3.5 py-2.5 text-xs">
              <Switch
                checked={mysqlRunning}
                disabled={!mysqlFound || busyService === "mysql"}
                onCheckedChange={() => handleToggleService("mysql", mysqlRunning)}
                aria-label="Toggle MySQL"
              />
              <div className="flex min-w-0 items-center gap-2">
                <span className="font-medium text-[#fafafa]">MySQL</span>
                {mysqlFound ? (
                  <span className="truncate font-mono text-[11px] text-[#a1a1aa]">
                    {activeMysqlVer || ""}
                  </span>
                ) : (
                  <span className="text-[11px] text-[#a1a1aa]">Not installed</span>
                )}
              </div>
              <div>
                <Badge variant="secondary" className="font-mono">
                  {config.mysql_port}
                </Badge>
              </div>
              <div className="text-right">
                {mysqlFound ? (
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => {
                      const target = activeMysqlFolder
                        ? `${layout?.data_dir || `${config.root_path}\\data`}\\${activeMysqlFolder}`
                        : layout?.data_dir || `${config.root_path}\\data`;
                      handleOpenFolder(target);
                    }}
                  >
                    Data
                  </Button>
                ) : (
                  <Button
                    variant="link"
                    size="xs"
                    onClick={() => openSetupDialog("first-run")}
                    className="text-[#f59e0b]"
                  >
                    Install
                  </Button>
                )}
              </div>
            </div>

            {/* PHP Row */}
            <div className="grid grid-cols-[44px_1fr_84px_84px] items-center px-3.5 py-2.5 text-xs">
              <div className="flex items-center pl-2">
                <span
                  className={`h-2 w-2 rounded-full ${
                    !activePhp
                      ? "bg-[#f59e0b]"
                      : activePhpSec?.severity === "critical_cve" ||
                        activePhpSec?.severity === "end_of_life"
                      ? "bg-[#ef4444]"
                      : activePhpSec?.severity === "security_patch_available"
                      ? "bg-[#f59e0b]"
                      : "bg-[#22c55e]"
                  }`}
                />
              </div>
              <div className="flex min-w-0 items-center gap-2">
                <span className="font-medium text-[#fafafa]">PHP</span>
                {activePhp ? (
                  <>
                    <span className="truncate font-mono text-[11px] text-[#a1a1aa]">
                      {activePhp.version}
                    </span>
                    {activePhpSec?.severity === "patched" ? (
                      <Badge variant="success">Secure</Badge>
                    ) : activePhpSec?.severity === "security_patch_available" ||
                      activePhpSec?.severity === "critical_cve" ||
                      activePhpSec?.severity === "end_of_life" ? (
                      <Badge variant="warning">Patch</Badge>
                    ) : null}
                  </>
                ) : (
                  <Badge variant="warning">Not installed</Badge>
                )}
              </div>
              <div>
                {activePhp && (
                  <Badge variant="outline" className="font-mono">
                    {activePhp.has_apache_dll ? "TS" : "NTS"}
                  </Badge>
                )}
              </div>
              <div className="text-right">
                {activePhp ? (
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => {
                      setPhpModalTab("settings");
                      setActiveModal("php");
                    }}
                  >
                    php.ini
                  </Button>
                ) : (
                  <Button
                    variant="link"
                    size="xs"
                    onClick={() => openSetupDialog("first-run")}
                    className="text-[#f59e0b]"
                  >
                    Install
                  </Button>
                )}
              </div>
            </div>
          </Card>

          {/* Quick Projects Bar */}
          <div className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#0f0f12] px-3 py-1.5 text-xs">
            <div className="flex items-center gap-2">
              <span className="text-[#a1a1aa]">Detected Sites</span>
              <Badge variant="secondary" className="font-mono">
                {projects.length} .test
              </Badge>
            </div>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="outline" size="xs">
                  Open Site
                  <ChevronDown className="h-3 w-3 text-[#a1a1aa]" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuLabel>Projects (.test)</DropdownMenuLabel>
                {projects.length === 0 ? (
                  <DropdownMenuItem disabled>No projects detected</DropdownMenuItem>
                ) : (
                  projects.map((proj) => (
                    <DropdownMenuItem
                      key={proj.project_path}
                      onClick={() => openUrl(`http://${proj.domain}${portSuffix}`)}
                      className="font-mono text-[11px]"
                    >
                      <span className="flex items-center justify-between gap-3 w-full">
                        <span>{proj.domain}</span>
                        <ExternalLink className="h-3 w-3 text-[#a1a1aa]" />
                      </span>
                    </DropdownMenuItem>
                  ))
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem onClick={() => setActiveModal("projects")}>
                  Manage Virtual Hosts...
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </main>

        {/* Collapsible Bottom Log Drawer */}
        {showLogs && (
          <LogDrawer
            logs={logs}
            onClear={async () => {
              await api.clearServiceLogs();
              setLogs([]);
            }}
            onClose={() => setShowLogs(false)}
          />
        )}

        {/* C. Pinned Bottom Action Bar */}
        <footer className="grid shrink-0 grid-cols-5 gap-2 border-t border-[#27272a] bg-[#0f0f12] p-3">
          {anyRunning ? (
            <Button
              variant="destructive"
              disabled={busyService !== null}
              onClick={handleStopAll}
            >
              <Square className="h-3 w-3 fill-current" />
              Stop All
            </Button>
          ) : (
            <Button
              variant="default"
              disabled={busyService !== null}
              onClick={handleStartAll}
            >
              <Play className="h-3 w-3 fill-current" />
              Start All
            </Button>
          )}

          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline">
                <Globe className="h-3.5 w-3.5" />
                Web
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start">
              <DropdownMenuLabel>Projects (.test)</DropdownMenuLabel>
              {projects.length === 0 ? (
                <DropdownMenuItem disabled>No projects detected</DropdownMenuItem>
              ) : (
                projects.map((proj) => (
                  <DropdownMenuItem
                    key={proj.project_path}
                    onClick={() => openUrl(`http://${proj.domain}${portSuffix}`)}
                    className="font-mono text-[11px]"
                  >
                    {proj.domain}
                  </DropdownMenuItem>
                ))
              )}
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={handlePickProjectsDir}>
                Pick Projects Folder...
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => setActiveModal("projects")}>
                Manage Virtual Hosts...
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>

          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline">
                <Database className="h-3.5 w-3.5" />
                Database
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="center">
              <DropdownMenuLabel>
                127.0.0.1:{config.mysql_port} • root
              </DropdownMenuLabel>
              <DropdownMenuItem
                onClick={() => openUrl(`http://localhost${portSuffix}/phpmyadmin`)}
              >
                Open phpMyAdmin
              </DropdownMenuItem>
              <DropdownMenuItem
                onClick={() => {
                  const target = activeMysqlFolder
                    ? `${layout?.data_dir || `${config.root_path}\\data`}\\${activeMysqlFolder}`
                    : layout?.data_dir || `${config.root_path}\\data`;
                  handleOpenFolder(target);
                }}
              >
                Open Data Folder
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>

          <Button variant="outline" onClick={handleOpenTerminal}>
            <Terminal className="h-3.5 w-3.5" />
            Terminal
          </Button>

          <Button
            variant="outline"
            onClick={() => handleOpenFolder(effectiveProjectsDir)}
            title={effectiveProjectsDir}
          >
            <Folder className="h-3.5 w-3.5" />
            Root
          </Button>
        </footer>

        {/* Modals */}
        {setupMode && firstRunStatus && (
          <FirstRunSetup
            status={firstRunStatus}
            progress={stackProgress}
            busy={stackBusy}
            error={stackError}
            mode={setupMode}
            lastAction={stackLastAction}
            manifestUrl={config.manifest_url}
            onInstallDefault={handleInstallDefaultStack}
            onOpenBinFolder={handleOpenBinFolder}
            onSaveManifestUrl={handleSaveManifestUrl}
            onRescan={handleRescanSetup}
            onSkip={async () => {
              setupDismissedRef.current = true;
              try {
                await api.dismissFirstRunSetup();
              } catch {
                // ignore
              }
              setSetupMode(null);
            }}
            onRetry={handleInstallDefaultStack}
            onClose={() => setSetupMode(null)}
          />
        )}

        {activeModal === "php" && (
          <PhpModal
            config={config}
            phpVersions={inventory?.php || []}
            initialTab={phpModalTab}
            onSwitchPhp={handleSwitchPhp}
            onClose={() => setActiveModal(null)}
            onNotify={notify}
          />
        )}

        {activeModal === "projects" && (
          <ProjectsHostsModal
            config={config}
            projects={projects}
            effectiveDir={effectiveProjectsDir}
            onSetProjectsDir={handleSelectProjectsDir}
            onSyncVhosts={async () => {
              try {
                const res = await api.syncVirtualHosts();
                await refreshCoreState();
                notify(
                  "success",
                  res.validation_message || `Synced ${res.projects.length} virtual host(s).`
                );
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onSyncHosts={async () => {
              try {
                const msg = await api.syncHostsFile();
                await refreshCoreState();
                notify("success", msg);
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onAddLinkedProject={async (name, path, domain) => {
              try {
                await api.addLinkedProject(name, path, domain);
                await refreshCoreState();
                notify("success", `Linked '${name}'.`);
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onRemoveLinkedProject={async (path) => {
              try {
                await api.removeLinkedProject(path);
                await refreshCoreState();
                notify("success", "Unlinked project.");
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onClose={() => setActiveModal(null)}
          />
        )}

        {activeModal === "hosts" && (
          <HostsModal
            projects={projects}
            onSyncHosts={async () => {
              try {
                const msg = await api.syncHostsFile();
                await refreshCoreState();
                notify("success", msg);
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onClose={() => setActiveModal(null)}
          />
        )}

        {activeModal === "security" && (
          <SecurityUpdatesModal
            config={config}
            audit={audit}
            appUpdate={appUpdate}
            progress={progress}
            checking={checkingSecurity}
            installing={installingPkg}
            onRunAudit={() => handleRunSecurityAudit(false)}
            onCheckAppUpdate={async () => {
              try {
                setAppUpdate(await api.checkAppUpdate());
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onInstallPhpRec={handleInstallPhpRec}
            onInstallBinary={handleInstallBinary}
            onToggleAutoPatch={async (enabled) => {
              try {
                await api.updateSettings({
                  rootPath: config.root_path,
                  projectsDir: config.projects_dir,
                  apachePort: config.apache_port,
                  apacheSslPort: config.apache_ssl_port,
                  mysqlPort: config.mysql_port,
                  manifestUrl: config.manifest_url,
                  autoApplySameBranchSecurityPatches: enabled,
                  autoUpdateHosts: config.auto_update_hosts,
                });
                await refreshCoreState();
              } catch (err) {
                notify("error", String(err));
              }
            }}
            onRemindLater={async () => {
              await api.snoozeSecurityPrompt(24);
              setActiveModal(null);
            }}
            onSkipVersion={async (ver) => {
              await api.skipPhpVersion(ver);
              setActiveModal(null);
            }}
            onClose={() => setActiveModal(null)}
          />
        )}

        {activeModal === "settings" && (
          <SettingsModal
            config={config}
            layout={layout}
            projects={projects}
            onSaveSettings={async (payload) => {
              try {
                await api.updateSettings({
                  ...payload,
                  firstLaunchCompleted: true,
                });
                await refreshCoreState();
                notify("success", "Saved settings.");
              } catch (err) {
                notify("error", String(err));
                throw err;
              }
            }}
            onClose={() => setActiveModal(null)}
          />
        )}
      </div>
    </TooltipProvider>
  );
}

export default App;

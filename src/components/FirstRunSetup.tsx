import React from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  ExternalLink,
  FolderOpen,
  Loader2,
  RefreshCw,
} from "lucide-react";
import type { FirstRunStatus, StackInstallProgressEvent } from "../types";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./ui/dialog";

interface FirstRunSetupProps {
  status: FirstRunStatus;
  progress: StackInstallProgressEvent | null;
  busy: boolean;
  error: string | null;
  mode: "first-run" | "manual";
  lastAction: "install" | null;
  manifestUrl: string | null;
  onInstallDefault: () => void;
  onOpenBinFolder: () => void;
  onSaveManifestUrl: (url: string) => Promise<void>;
  onRescan: () => Promise<void> | void;
  onSkip: () => void;
  onRetry: () => void;
  onClose?: () => void;
}

const COMPONENTS: Array<{
  key: "apache_found" | "php_found" | "mysql_found";
  label: string;
  url: string;
  note: string;
}> = [
  {
    key: "apache_found",
    label: "Apache",
    url: "https://www.apachelounge.com/download/",
    note: "VS17 Win64 ZIP",
  },
  {
    key: "php_found",
    label: "PHP",
    url: "https://windows.php.net/download/",
    note: "VS17 x64 TS",
  },
  {
    key: "mysql_found",
    label: "MySQL",
    url: "https://dev.mysql.com/downloads/mysql/",
    note: "Win x64 ZIP",
  },
];

export const FirstRunSetup: React.FC<FirstRunSetupProps> = ({
  status,
  progress,
  busy,
  error,
  lastAction,
  manifestUrl,
  onInstallDefault,
  onOpenBinFolder,
  onSaveManifestUrl: _onSaveManifestUrl,
  onRescan,
  onSkip,
  onRetry,
  onClose,
}) => {
  const [hint, setHint] = React.useState<string | null>(null);

  const hasManifest = Boolean(manifestUrl && manifestUrl.trim());
  const binPath = `${status.root_path}\\bin`;

  const handleInstallClick = () => {
    setHint(null);
    onInstallDefault();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && (onClose ? onClose() : onSkip())}>
      <DialogContent hideClose={busy}>
        <DialogHeader>
          <DialogTitle>First-Run Stack Setup</DialogTitle>
          <DialogDescription>
            Install or import Apache, Thread Safe PHP, and MySQL into {status.root_path}\bin\
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-3 overflow-y-auto p-4 text-xs">
          <div className="grid grid-cols-3 gap-2">
            {COMPONENTS.map((comp) => {
              const present = status[comp.key];
              return (
                <div
                  key={comp.key}
                  className="flex flex-col justify-between gap-1.5 rounded-md border border-[#27272a] bg-[#18181b] px-2.5 py-2"
                >
                  <div className="flex items-center justify-between gap-1">
                    <span className="font-medium text-[#fafafa]">{comp.label}</span>
                    {present ? (
                      <Badge variant="success">
                        <CheckCircle2 className="h-2.5 w-2.5" />
                        Ready
                      </Badge>
                    ) : (
                      <Badge variant="warning">Missing</Badge>
                    )}
                  </div>
                  {!present && (
                    <div className="flex items-center justify-between gap-1 pt-0.5">
                      <span
                        className="truncate text-[10px] text-[#a1a1aa]"
                        title={comp.note}
                      >
                        {comp.note}
                      </span>
                      <button
                        type="button"
                        onClick={() => openUrl(comp.url).catch(() => {})}
                        title={`${comp.note} — ${comp.url}`}
                        className="inline-flex shrink-0 items-center gap-0.5 text-[10px] font-medium text-[#fafafa] underline-offset-2 hover:underline cursor-pointer"
                      >
                        Download
                        <ExternalLink className="h-2.5 w-2.5 text-[#a1a1aa]" />
                      </button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {hint && (
            <div className="rounded-md border border-[#f59e0b]/40 bg-[#f59e0b]/10 p-2.5 text-[11px] text-[#f59e0b]">
              {hint}
            </div>
          )}

          {progress && !error && progress.phase !== "error" && (
            <div className="space-y-1.5 rounded-md border border-[#27272a] bg-[#18181b] p-3">
              <div className="flex items-center justify-between text-[11px]">
                <span className="flex min-w-0 items-center gap-1.5 truncate pr-2 font-medium text-[#fafafa]">
                  {busy && <Loader2 className="h-3 w-3 shrink-0 animate-spin" />}
                  <span className="truncate">{progress.label}</span>
                </span>
                <span className="shrink-0 font-mono text-[#a1a1aa]">{progress.percent ?? 0}%</span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#09090b]">
                <div
                  className={`h-full transition-all ${
                    progress.phase === "error"
                      ? "bg-[#ef4444]"
                      : progress.phase === "complete"
                      ? "bg-[#22c55e]"
                      : "bg-[#fafafa]"
                  }`}
                  style={{ width: `${progress.percent ?? 0}%` }}
                />
              </div>
            </div>
          )}

          {error && (
            <div className="flex items-start justify-between gap-2 rounded-md border border-[#ef4444]/40 bg-[#ef4444]/10 p-2.5 text-[11px] text-[#ef4444]">
              <div className="flex items-start gap-1.5">
                <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                <span className="break-words">{error}</span>
              </div>
              <Button variant="outline" size="xs" onClick={onRetry} disabled={busy}>
                Retry
              </Button>
            </div>
          )}
        </div>

        <DialogFooter>
          <div className="flex items-center gap-2">
            <Button variant="ghost" size="sm" onClick={onSkip} disabled={busy}>
              Not Now
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => onRescan()}
              disabled={busy}
              title="Re-scan bin folder for manually placed binaries"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              Re-scan
            </Button>
          </div>
          <div className="flex flex-wrap items-center justify-end gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={onOpenBinFolder}
              disabled={busy}
              title={`Open ${binPath}`}
            >
              <FolderOpen className="h-3.5 w-3.5" />
              Open bin Folder
            </Button>
            <Button
              variant="default"
              size="sm"
              onClick={handleInstallClick}
              disabled={busy}
              title={
                hasManifest
                  ? "Download and install the default stack from the configured manifest"
                  : "Configure a manifest.json URL first"
              }
            >
              <Download className="h-3.5 w-3.5" />
              {busy && lastAction === "install" ? "Installing..." : "Install Default Stack"}
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

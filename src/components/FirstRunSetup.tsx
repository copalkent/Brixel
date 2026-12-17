import React from "react";
import { AlertTriangle, CheckCircle2, Download, FolderInput, Loader2 } from "lucide-react";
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
  lastAction: "install" | "laragon" | null;
  onInstallDefault: () => void;
  onImportLaragon: () => void;
  onSkip: () => void;
  onRetry: () => void;
  onClose?: () => void;
}

const COMPONENTS: Array<{ key: "apache_found" | "php_found" | "mysql_found"; label: string }> = [
  { key: "apache_found", label: "Apache" },
  { key: "php_found", label: "PHP" },
  { key: "mysql_found", label: "MySQL" },
];

export const FirstRunSetup: React.FC<FirstRunSetupProps> = ({
  status,
  progress,
  busy,
  error,
  onInstallDefault,
  onImportLaragon,
  onSkip,
  onRetry,
  onClose,
}) => {
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && (onClose ? onClose() : onSkip())}>
      <DialogContent hideClose={busy}>
        <DialogHeader>
          <DialogTitle>First-Run Stack Setup</DialogTitle>
          <DialogDescription>
            Install or import Apache, Thread Safe PHP, and MySQL into C:\Brixel\bin\
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-3 p-4 text-xs">
          <div className="grid grid-cols-3 gap-2">
            {COMPONENTS.map((comp) => {
              const present = status[comp.key];
              return (
                <div
                  key={comp.key}
                  className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-2.5 py-2"
                >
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
              );
            })}
          </div>

          {progress && (
            <div className="space-y-1.5 rounded-md border border-[#27272a] bg-[#18181b] p-3">
              <div className="flex items-center justify-between text-[11px]">
                <span className="flex items-center gap-1.5 truncate font-medium text-[#fafafa]">
                  {busy && <Loader2 className="h-3 w-3 animate-spin" />}
                  {progress.label}
                </span>
                <span className="font-mono text-[#a1a1aa]">{progress.percent}%</span>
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
                  style={{ width: `${progress.percent}%` }}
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
          <Button variant="ghost" size="sm" onClick={onSkip} disabled={busy}>
            Not Now
          </Button>
          <div className="flex items-center gap-2">
            {status.laragon_bin && (
              <Button
                variant="outline"
                size="sm"
                onClick={onImportLaragon}
                disabled={busy}
                title={`Import from ${status.laragon_bin}`}
              >
                <FolderInput className="h-3.5 w-3.5" />
                Import from Laragon
              </Button>
            )}
            <Button variant="default" size="sm" onClick={onInstallDefault} disabled={busy}>
              <Download className="h-3.5 w-3.5" />
              {busy ? "Installing..." : "Install Default Stack"}
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

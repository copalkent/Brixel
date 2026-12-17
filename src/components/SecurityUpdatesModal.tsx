import React from "react";
import {
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  Download,
  Package,
  RefreshCw,
} from "lucide-react";
import type {
  AppUpdateCheckResult,
  BrixelConfig,
  DownloadProgressEvent,
  SecurityAuditReport,
  UpgradeRecommendation,
} from "../types";
import { ModalFrame } from "./ModalFrame";
import { SecurityStatusBadge } from "./StatusBadges";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Switch } from "./ui/switch";

interface SecurityUpdatesModalProps {
  config: BrixelConfig;
  audit: SecurityAuditReport | null;
  appUpdate: AppUpdateCheckResult | null;
  progress: DownloadProgressEvent | null;
  checking: boolean;
  installing: boolean;
  onRunAudit: () => void;
  onCheckAppUpdate: () => void;
  onInstallPhpRec: (rec: UpgradeRecommendation, switchAfter: boolean) => void;
  onInstallBinary: (
    kind: "apache" | "mysql",
    folder: string,
    url: string,
    sha256: string
  ) => void;
  onToggleAutoPatch: (enabled: boolean) => void;
  onRemindLater: () => void;
  onSkipVersion: (version: string) => void;
  onClose: () => void;
}

export const SecurityUpdatesModal: React.FC<SecurityUpdatesModalProps> = ({
  config,
  audit,
  appUpdate,
  progress,
  checking,
  installing,
  onRunAudit,
  onCheckAppUpdate,
  onInstallPhpRec,
  onInstallBinary,
  onToggleAutoPatch,
  onRemindLater,
  onSkipVersion,
  onClose,
}) => {
  const renderRec = (rec: UpgradeRecommendation, title: string) => {
    const canInstall = Boolean(rec.download_url && rec.sha256);
    return (
      <div className="space-y-1.5 rounded-md border border-[#27272a] bg-[#09090b] p-2.5 text-xs">
        <div className="flex items-center justify-between gap-2">
          <div>
            <div className="text-[10px] font-semibold uppercase tracking-wider text-[#a1a1aa]">
              {title}
            </div>
            <div className="font-mono font-semibold text-[#fafafa]">
              PHP {rec.target_version}{" "}
              <span className="text-[11px] font-normal text-[#a1a1aa]">
                ({rec.vs_build || "vs?"} {rec.arch || ""})
              </span>
            </div>
          </div>
          {rec.apache_compatible ? (
            <Badge variant="success">
              <CheckCircle2 className="h-2.5 w-2.5" />
              Compatible
            </Badge>
          ) : (
            <Badge variant="destructive">
              <AlertTriangle className="h-2.5 w-2.5" />
              Mismatch
            </Badge>
          )}
        </div>

        <ul className="space-y-0.5 text-[11px] text-[#a1a1aa]">
          {rec.compatibility_notes.map((n, i) => (
            <li key={i}>• {n}</li>
          ))}
        </ul>

        <div className="flex flex-wrap items-center gap-1.5 pt-1">
          {canInstall && (
            <>
              <Button
                variant="default"
                size="xs"
                onClick={() => onInstallPhpRec(rec, true)}
                disabled={installing}
              >
                <Download className="h-3 w-3" />
                Update Now
              </Button>
              <Button
                variant="outline"
                size="xs"
                onClick={() => onInstallPhpRec(rec, false)}
                disabled={installing}
              >
                Side-by-Side
              </Button>
            </>
          )}
          <Button
            variant="ghost"
            size="xs"
            onClick={() => onSkipVersion(rec.target_version)}
            disabled={installing}
          >
            Skip {rec.target_version}
          </Button>
        </div>
      </div>
    );
  };

  return (
    <ModalFrame
      title="Update & Security Audit"
      subtitle="php.watch API + SHA-256 verified binary installer"
      onClose={onClose}
      footer={
        <>
          <Button variant="outline" size="sm" onClick={onRemindLater}>
            Remind Me Later
          </Button>
          <div className="flex items-center gap-1.5">
            <Button variant="outline" size="sm" onClick={onCheckAppUpdate}>
              <Package className="h-3 w-3" />
              App Update
            </Button>
            <Button variant="default" size="sm" onClick={onRunAudit} disabled={checking}>
              <RefreshCw className={`h-3 w-3 ${checking ? "animate-spin" : ""}`} />
              {checking ? "Checking..." : "Check Now"}
            </Button>
          </div>
        </>
      }
    >
      <div className="space-y-3">
        {progress && (
          <div className="space-y-1.5 rounded-md border border-[#27272a] bg-[#18181b] p-2.5 text-xs">
            <div className="flex items-center justify-between text-[11px] text-[#fafafa]">
              <span className="truncate font-medium">
                {progress.package_name}: {progress.message}
              </span>
              <span className="font-mono text-[#a1a1aa]">
                {progress.percent !== null ? `${progress.percent}%` : progress.stage}
              </span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#09090b]">
              <div
                className={`h-full transition-all ${
                  progress.stage === "error"
                    ? "bg-[#ef4444]"
                    : progress.stage === "complete"
                    ? "bg-[#22c55e]"
                    : "bg-[#fafafa]"
                }`}
                style={{ width: `${progress.percent ?? 100}%` }}
              />
            </div>
          </div>
        )}

        {audit && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#18181b] px-3 py-1.5 text-[11px]">
            <span className="text-[#a1a1aa]">
              php.watch:{" "}
              <strong className={audit.php_watch_reachable ? "text-[#22c55e]" : "text-[#ef4444]"}>
                {audit.php_watch_reachable ? "Connected" : "Unreachable"}
              </strong>
            </span>
            <span className="text-[#a1a1aa]">
              Manifest:{" "}
              <strong className={audit.manifest_loaded ? "text-[#22c55e]" : "text-[#a1a1aa]"}>
                {audit.manifest_loaded ? "Loaded" : "Not configured"}
              </strong>
            </span>
          </div>
        )}

        <div className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2 text-xs">
          <div>
            <div className="font-medium text-[#fafafa]">
              Auto-apply same-branch security patches
            </div>
            <div className="text-[10px] text-[#a1a1aa]">
              Requires configured SHA-256 manifest; still prompts before branch jumps.
            </div>
          </div>
          <Switch
            checked={config.auto_apply_same_branch_security_patches}
            onCheckedChange={onToggleAutoPatch}
          />
        </div>

        {!audit || audit.php_statuses.length === 0 ? (
          <div className="rounded-md border border-dashed border-[#27272a] py-5 text-center text-xs text-[#a1a1aa]">
            {audit
              ? "No PHP installations found in bin/php/ to audit."
              : "Click 'Check Now' to audit installed PHP versions."}
          </div>
        ) : (
          <div className="space-y-2.5">
            {audit.php_statuses.map((st) => (
              <div
                key={st.folder_name}
                className="space-y-2 rounded-md border border-[#27272a] bg-[#18181b] p-3"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <span className="font-mono text-xs font-semibold text-[#fafafa]">
                      PHP {st.current_version}
                    </span>
                    <span className="ml-1.5 font-mono text-[10px] text-[#a1a1aa]">
                      ({st.folder_name})
                    </span>
                  </div>
                  <SecurityStatusBadge severity={st.severity} label={st.status_label} />
                </div>

                {st.matching_cves.length > 0 && (
                  <div className="space-y-0.5 rounded-md border border-[#ef4444]/40 bg-[#ef4444]/10 px-2.5 py-1.5 text-[11px] text-[#fafafa]">
                    {st.matching_cves.map((cve) => (
                      <div key={cve.id}>
                        <span className="font-mono font-semibold text-[#ef4444]">{cve.id}</span>:{" "}
                        {cve.summary} (fixed {cve.affected_below}+)
                      </div>
                    ))}
                  </div>
                )}

                {st.primary_recommendation &&
                  renderRec(st.primary_recommendation, "Primary: Same-Branch Patch")}
                {st.secondary_recommendation &&
                  renderRec(st.secondary_recommendation, "Secondary: Latest Active Branch")}
              </div>
            ))}
          </div>
        )}

        {audit && (audit.apache_updates.length > 0 || audit.mysql_updates.length > 0) && (
          <div className="space-y-1.5">
            {[...audit.apache_updates, ...audit.mysql_updates].map((item) => (
              <div
                key={`${item.service}-${item.latest_version}`}
                className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2 text-xs"
              >
                <div>
                  <span className="font-semibold uppercase text-[#fafafa]">
                    {item.service} {item.latest_version}
                  </span>
                  <span className="ml-2 text-[11px] text-[#a1a1aa]">
                    (installed: {item.current_version || "none"})
                  </span>
                </div>
                {item.update_available ? (
                  <Button
                    variant="default"
                    size="xs"
                    onClick={() =>
                      onInstallBinary(
                        item.service as "apache" | "mysql",
                        item.target_folder,
                        item.download_url,
                        item.sha256
                      )
                    }
                    disabled={installing}
                  >
                    Install
                  </Button>
                ) : (
                  <Badge variant="success">Up to date</Badge>
                )}
              </div>
            ))}
          </div>
        )}

        {appUpdate && (
          <div className="rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2 text-[11px]">
            {appUpdate.update_available ? (
              <span className="inline-flex items-center gap-1 text-[#22c55e]">
                <ArrowUpRight className="h-3.5 w-3.5" />
                Brixel v{appUpdate.latest_version} available! {appUpdate.notes}
              </span>
            ) : appUpdate.error ? (
              <span className="text-[#a1a1aa]">{appUpdate.error}</span>
            ) : (
              <span className="text-[#22c55e]">
                Brixel v{appUpdate.current_version} is up to date.
              </span>
            )}
          </div>
        )}
      </div>
    </ModalFrame>
  );
};

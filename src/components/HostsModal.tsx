import React from "react";
import { CheckCircle2, RefreshCw, Shield } from "lucide-react";
import { api } from "../api";
import type { ProjectVhost } from "../types";
import { ModalFrame } from "./ModalFrame";
import { Button } from "./ui/button";

interface HostsModalProps {
  projects: ProjectVhost[];
  onSyncHosts: () => Promise<void>;
  onClose: () => void;
}

export const HostsModal: React.FC<HostsModalProps> = ({
  projects,
  onSyncHosts,
  onClose,
}) => {
  const [entries, setEntries] = React.useState<string[]>([]);
  const [loading, setLoading] = React.useState(false);
  const [syncing, setSyncing] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  const loadHosts = React.useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setEntries(await api.getBrixelHostsEntries());
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  React.useEffect(() => {
    loadHosts();
  }, [loadHosts]);

  const handleSync = async () => {
    setSyncing(true);
    try {
      await onSyncHosts();
      await loadHosts();
    } finally {
      setSyncing(false);
    }
  };

  return (
    <ModalFrame
      title="Windows Hosts Entries"
      subtitle="C:\Windows\System32\drivers\etc\hosts (# BEGIN BRIXEL ... # END BRIXEL)"
      onClose={onClose}
      footer={
        <>
          <Button variant="outline" size="sm" onClick={loadHosts} disabled={loading}>
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
            Refresh
          </Button>
          <Button
            variant="default"
            size="sm"
            onClick={handleSync}
            disabled={syncing || projects.length === 0}
          >
            <Shield className="h-3 w-3" />
            {syncing ? "Updating (UAC)..." : "Sync Hosts (UAC)"}
          </Button>
        </>
      }
    >
      <div className="space-y-2.5 text-xs">
        {error && (
          <div className="rounded-md border border-[#ef4444]/40 bg-[#ef4444]/10 px-2.5 py-1.5 text-[11px] text-[#ef4444]">
            {error}
          </div>
        )}

        <div className="rounded-md border border-[#27272a] bg-[#18181b] p-3 font-mono text-[11px] text-[#fafafa]">
          <div className="text-[#a1a1aa]"># BEGIN BRIXEL</div>
          {entries.length === 0 ? (
            <div className="py-1 text-[#a1a1aa]">(no managed .test entries yet)</div>
          ) : (
            entries.map((domain) => (
              <div key={domain} className="flex items-center justify-between py-0.5">
                <span>127.0.0.1 {domain}</span>
                <CheckCircle2 className="h-3 w-3 text-[#22c55e]" />
              </div>
            ))
          )}
          <div className="text-[#a1a1aa]"># END BRIXEL</div>
        </div>

        <p className="text-[11px] text-[#a1a1aa]">
          Brixel runs unprivileged and invokes a minimal UAC helper solely for entries inside{" "}
          <code className="text-[#fafafa]"># BEGIN BRIXEL</code> /{" "}
          <code className="text-[#fafafa]"># END BRIXEL</code>.
        </p>
      </div>
    </ModalFrame>
  );
};

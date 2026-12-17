import React from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  Plus,
  RefreshCw,
  Shield,
  Trash2,
} from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { BrixelConfig, ProjectVhost } from "../types";
import { ModalFrame } from "./ModalFrame";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";

interface ProjectsHostsModalProps {
  config: BrixelConfig;
  projects: ProjectVhost[];
  effectiveDir: string;
  onSetProjectsDir: (path: string) => void;
  onSyncVhosts: () => Promise<void>;
  onSyncHosts: () => Promise<void>;
  onAddLinkedProject: (name: string, path: string, domain: string | null) => Promise<void>;
  onRemoveLinkedProject: (path: string) => Promise<void>;
  onClose: () => void;
}

export const ProjectsHostsModal: React.FC<ProjectsHostsModalProps> = ({
  config,
  projects,
  effectiveDir,
  onSetProjectsDir,
  onSyncVhosts,
  onSyncHosts,
  onAddLinkedProject,
  onRemoveLinkedProject,
  onClose,
}) => {
  const [showLink, setShowLink] = React.useState(false);
  const [name, setName] = React.useState("");
  const [path, setPath] = React.useState("");
  const [domain, setDomain] = React.useState("");
  const [syncing, setSyncing] = React.useState(false);
  const [hostsBusy, setHostsBusy] = React.useState(false);

  const portSuffix = config.apache_port === 80 ? "" : `:${config.apache_port}`;

  const pickProjectsDir = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Projects Directory",
    });
    if (typeof selected === "string" && selected) {
      onSetProjectsDir(selected);
    }
  };

  const pickLinkedDir = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Project Folder to Link",
    });
    if (typeof selected === "string" && selected) {
      setPath(selected);
      if (!name) {
        const parts = selected.split(/[\\/]/).filter(Boolean);
        setName(parts[parts.length - 1] || "project");
      }
    }
  };

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !path.trim()) return;
    await onAddLinkedProject(name.trim(), path.trim(), domain.trim() || null);
    setName("");
    setPath("");
    setDomain("");
    setShowLink(false);
  };

  return (
    <ModalFrame
      title="Virtual Hosts & Projects"
      subtitle={effectiveDir}
      onClose={onClose}
      footer={
        <>
          <Button variant="outline" size="sm" onClick={() => setShowLink((v) => !v)}>
            <Plus className="h-3.5 w-3.5" />
            Link Folder
          </Button>
          <div className="flex items-center gap-1.5">
            <Button
              variant="outline"
              size="sm"
              onClick={async () => {
                setSyncing(true);
                try {
                  await onSyncVhosts();
                } finally {
                  setSyncing(false);
                }
              }}
              disabled={syncing}
            >
              <RefreshCw className={`h-3 w-3 ${syncing ? "animate-spin" : ""}`} />
              Sync (httpd -t)
            </Button>
            <Button
              variant="default"
              size="sm"
              onClick={async () => {
                setHostsBusy(true);
                try {
                  await onSyncHosts();
                } finally {
                  setHostsBusy(false);
                }
              }}
              disabled={hostsBusy || projects.length === 0}
            >
              <Shield className="h-3 w-3" />
              {hostsBusy ? "Updating..." : "Sync Hosts (UAC)"}
            </Button>
          </div>
        </>
      }
    >
      <div className="space-y-2.5">
        <div className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#18181b] px-3 py-1.5 text-xs">
          <span className="truncate font-mono text-[#fafafa]">{effectiveDir}</span>
          <Button variant="outline" size="xs" onClick={pickProjectsDir}>
            <FolderOpen className="h-3 w-3" />
            Change
          </Button>
        </div>

        {showLink && (
          <form
            onSubmit={handleAdd}
            className="space-y-2 rounded-md border border-[#27272a] bg-[#18181b] p-2.5 text-xs"
          >
            <div className="grid grid-cols-2 gap-2">
              <input
                type="text"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Project name"
                required
                className="rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 text-[#fafafa] focus:border-[#52525b] focus:outline-none"
              />
              <input
                type="text"
                value={domain}
                onChange={(e) => setDomain(e.target.value)}
                placeholder="custom.test (optional)"
                className="rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-[#fafafa] focus:border-[#52525b] focus:outline-none"
              />
            </div>
            <div className="flex gap-1.5">
              <input
                type="text"
                value={path}
                onChange={(e) => setPath(e.target.value)}
                placeholder="External project folder path"
                required
                className="flex-1 rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-[#fafafa] focus:border-[#52525b] focus:outline-none"
              />
              <Button type="button" variant="outline" size="xs" onClick={pickLinkedDir}>
                Browse
              </Button>
              <Button type="submit" variant="default" size="xs">
                Link
              </Button>
            </div>
          </form>
        )}

        {projects.length === 0 ? (
          <div className="rounded-md border border-dashed border-[#27272a] py-8 text-center text-xs text-[#a1a1aa]">
            No project folders found in <code>{effectiveDir}</code>.
          </div>
        ) : (
          <div className="space-y-1.5">
            {projects.map((proj) => {
              const url = `http://${proj.domain}${portSuffix}`;
              return (
                <div
                  key={proj.project_path}
                  className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2 text-xs"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <button
                        onClick={() => openUrl(url)}
                        className="inline-flex items-center gap-1 font-mono font-medium text-[#fafafa] hover:underline"
                      >
                        {proj.domain}
                        <ExternalLink className="h-3 w-3 text-[#a1a1aa]" />
                      </button>
                      {proj.is_public_root && <Badge variant="secondary">public/</Badge>}
                      {proj.is_linked && <Badge variant="outline">linked</Badge>}
                    </div>
                    <div
                      className="mt-0.5 truncate font-mono text-[10px] text-[#a1a1aa]"
                      title={proj.document_root}
                    >
                      {proj.document_root}
                    </div>
                    {proj.collision_warning && (
                      <div className="mt-0.5 flex items-center gap-1 text-[10px] text-[#f59e0b]">
                        <AlertTriangle className="h-3 w-3 shrink-0" />
                        <span>{proj.collision_warning}</span>
                      </div>
                    )}
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    {!proj.exists_on_disk ? (
                      <span className="text-[11px] text-[#ef4444]">Missing</span>
                    ) : proj.hosts_synced ? (
                      <span className="inline-flex items-center gap-1 text-[11px] text-[#22c55e]">
                        <CheckCircle2 className="h-3.5 w-3.5" />
                        hosts
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 text-[11px] text-[#f59e0b]">
                        <AlertTriangle className="h-3 w-3" />
                        pending
                      </span>
                    )}
                    {proj.is_linked && (
                      <Button
                        variant="ghost"
                        size="icon"
                        onClick={() => onRemoveLinkedProject(proj.project_path)}
                        title="Unlink"
                        className="h-6 w-6 hover:text-[#ef4444]"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </ModalFrame>
  );
};

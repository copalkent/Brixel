import React from "react";
import { Check, Copy, FolderOpen, Save } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import type { BrixelConfig, DirectoryLayoutStatus, ProjectVhost } from "../types";
import { ModalFrame } from "./ModalFrame";
import { Button } from "./ui/button";
import { Switch } from "./ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./ui/tabs";

interface SettingsModalProps {
  config: BrixelConfig;
  layout: DirectoryLayoutStatus | null;
  projects: ProjectVhost[];
  onSaveSettings: (payload: {
    rootPath: string;
    projectsDir: string;
    apachePort: number;
    apacheSslPort: number;
    mysqlPort: number;
    manifestUrl: string | null;
    autoApplySameBranchSecurityPatches: boolean;
    autoUpdateHosts: boolean;
  }) => Promise<void>;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  config,
  layout,
  projects,
  onSaveSettings,
  onClose,
}) => {
  const [tab, setTab] = React.useState<"general" | "ports">("general");
  const [rootPath, setRootPath] = React.useState(config.root_path);
  const [projectsDir, setProjectsDir] = React.useState(config.projects_dir || "");
  const [apachePort, setApachePort] = React.useState(String(config.apache_port));
  const [apacheSslPort, setApacheSslPort] = React.useState(String(config.apache_ssl_port));
  const [mysqlPort, setMysqlPort] = React.useState(String(config.mysql_port));
  const [manifestUrl, setManifestUrl] = React.useState(config.manifest_url || "");
  const [autoPatch, setAutoPatch] = React.useState(config.auto_apply_same_branch_security_patches);
  const [autoHosts, setAutoHosts] = React.useState(config.auto_update_hosts);
  const [saving, setSaving] = React.useState(false);
  const [copied, setCopied] = React.useState(false);

  const pickDir = async (setter: (v: string) => void, title: string) => {
    const selected = await open({ directory: true, multiple: false, title });
    if (typeof selected === "string" && selected) setter(selected);
  };

  const handleCopyJunction = () => {
    const target = layout?.active_php_junction || `${config.root_path}\\bin\\active-php`;
    navigator.clipboard.writeText(target);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await onSaveSettings({
        rootPath: rootPath.trim(),
        projectsDir: projectsDir.trim(),
        apachePort: Number(apachePort),
        apacheSslPort: Number(apacheSslPort),
        mysqlPort: Number(mysqlPort),
        manifestUrl: manifestUrl.trim() || null,
        autoApplySameBranchSecurityPatches: autoPatch,
        autoUpdateHosts: autoHosts,
      });
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const publicRootCount = projects.filter((p) => p.is_public_root).length;

  return (
    <ModalFrame
      title="Settings"
      subtitle="brixel.config.json"
      onClose={onClose}
      footer={
        <>
          <span className="text-[11px] text-[#a1a1aa]">
            Auto DocumentRoot: {publicRootCount}/{projects.length} using public/
          </span>
          <div className="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" form="brixel-settings-form" size="sm" disabled={saving}>
              <Save className="h-3.5 w-3.5" />
              {saving ? "Saving..." : "Save"}
            </Button>
          </div>
        </>
      }
    >
      <form id="brixel-settings-form" onSubmit={handleSubmit} className="text-xs">
        <Tabs value={tab} onValueChange={(v) => setTab(v as typeof tab)}>
          <TabsList className="w-full justify-start">
            <TabsTrigger value="general">Paths & CLI</TabsTrigger>
            <TabsTrigger value="ports">Ports & Updates</TabsTrigger>
          </TabsList>

          <TabsContent value="general" className="space-y-3">
            <div>
              <label className="block text-[11px] font-medium text-[#fafafa]">
                Portable Root Directory
              </label>
              <div className="mt-1 flex gap-1.5">
                <input
                  type="text"
                  value={rootPath}
                  onChange={(e) => setRootPath(e.target.value)}
                  className="flex-1 rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1.5 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                />
                <Button
                  type="button"
                  variant="outline"
                  size="icon"
                  onClick={() => pickDir(setRootPath, "Select Portable Root Directory")}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </Button>
              </div>
            </div>

            <div>
              <label className="block text-[11px] font-medium text-[#fafafa]">
                Projects Directory (empty = <code>www/</code>)
              </label>
              <div className="mt-1 flex gap-1.5">
                <input
                  type="text"
                  value={projectsDir}
                  onChange={(e) => setProjectsDir(e.target.value)}
                  placeholder="D:\Projects"
                  className="flex-1 rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1.5 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                />
                <Button
                  type="button"
                  variant="outline"
                  size="icon"
                  onClick={() => pickDir(setProjectsDir, "Select External Projects Directory")}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </Button>
              </div>
            </div>

            <div className="space-y-1.5 rounded-md border border-[#27272a] bg-[#18181b] p-2.5">
              <div className="text-[11px] font-medium text-[#fafafa]">
                CLI PHP PATH Junction (add once to Windows PATH)
              </div>
              <div className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1.5">
                <code className="truncate text-[11px] text-[#fafafa]">
                  {layout?.active_php_junction || `${config.root_path}\\bin\\active-php`}
                </code>
                <Button type="button" variant="outline" size="xs" onClick={handleCopyJunction}>
                  {copied ? (
                    <Check className="h-3 w-3 text-[#22c55e]" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                  {copied ? "Copied" : "Copy"}
                </Button>
              </div>
            </div>
          </TabsContent>

          <TabsContent value="ports" className="space-y-3">
            <div className="grid grid-cols-3 gap-2.5">
              <div>
                <label className="block text-[11px] text-[#a1a1aa]">Apache HTTP</label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={apachePort}
                  onChange={(e) => setApachePort(e.target.value)}
                  className="mt-1 w-full rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[#a1a1aa]">Apache HTTPS</label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={apacheSslPort}
                  onChange={(e) => setApacheSslPort(e.target.value)}
                  className="mt-1 w-full rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                />
              </div>
              <div>
                <label className="block text-[11px] text-[#a1a1aa]">MySQL</label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={mysqlPort}
                  onChange={(e) => setMysqlPort(e.target.value)}
                  className="mt-1 w-full rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label className="block text-[11px] text-[#a1a1aa]">
                Manifest URL (optional <code>manifest.json</code>)
              </label>
              <input
                type="url"
                value={manifestUrl}
                onChange={(e) => setManifestUrl(e.target.value)}
                placeholder="https://example.com/brixel/manifest.json"
                className="mt-1 w-full rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1.5 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
              />
            </div>

            <div className="space-y-2 pt-1">
              <div className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2">
                <span className="text-[#fafafa]">Auto-apply same-branch PHP security patches</span>
                <Switch checked={autoPatch} onCheckedChange={setAutoPatch} />
              </div>
              <div className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2">
                <span className="text-[#fafafa]">Auto-prompt UAC hosts sync on vhost updates</span>
                <Switch checked={autoHosts} onCheckedChange={setAutoHosts} />
              </div>
            </div>
          </TabsContent>
        </Tabs>
      </form>
    </ModalFrame>
  );
};

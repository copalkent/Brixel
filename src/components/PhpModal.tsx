import React from "react";
import { AlertTriangle, CheckCircle2, RefreshCw, Save, Search, ShieldCheck } from "lucide-react";
import { api } from "../api";
import type {
  BrixelConfig,
  PhpExtension,
  PhpInfoResult,
  PhpIniSettings,
  PhpInstallation,
} from "../types";
import { ModalFrame } from "./ModalFrame";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Switch } from "./ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./ui/tabs";

interface PhpModalProps {
  config: BrixelConfig;
  phpVersions: PhpInstallation[];
  initialTab?: "versions" | "settings" | "extensions" | "info";
  onSwitchPhp: (folderName: string) => Promise<void>;
  onClose: () => void;
  onNotify: (type: "success" | "error", msg: string) => void;
}

export const PhpModal: React.FC<PhpModalProps> = ({
  config,
  phpVersions,
  initialTab = "versions",
  onSwitchPhp,
  onClose,
  onNotify,
}) => {
  const [tab, setTab] = React.useState<"versions" | "settings" | "extensions" | "info">(
    initialTab
  );
  const [switchingFolder, setSwitchingFolder] = React.useState<string | null>(null);
  const [iniSettings, setIniSettings] = React.useState<PhpIniSettings | null>(null);
  const [iniSaving, setIniSaving] = React.useState(false);
  const [extensions, setExtensions] = React.useState<PhpExtension[]>([]);
  const [extSearch, setExtSearch] = React.useState("");
  const [extBusy, setExtBusy] = React.useState<string | null>(null);
  const [phpInfo, setPhpInfo] = React.useState<PhpInfoResult | null>(null);
  const [infoSearch, setInfoSearch] = React.useState("");
  const [loading, setLoading] = React.useState(false);
  const [loadError, setLoadError] = React.useState<string | null>(null);

  const loadAll = React.useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [iniRes, extRes, infoRes] = await Promise.allSettled([
        api.getPhpIniSettings(),
        api.getPhpExtensions(),
        api.getPhpInfo(),
      ]);
      if (iniRes.status === "fulfilled") setIniSettings(iniRes.value);
      else setLoadError(String(iniRes.reason));

      if (extRes.status === "fulfilled") setExtensions(extRes.value);
      if (infoRes.status === "fulfilled") setPhpInfo(infoRes.value);
    } finally {
      setLoading(false);
    }
  }, []);

  React.useEffect(() => {
    loadAll();
  }, [config.active_php_version, loadAll]);

  const handleSaveIni = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!iniSettings) return;
    setIniSaving(true);
    try {
      const updated = await api.savePhpIniSettings(iniSettings);
      setIniSettings(updated);
      onNotify("success", "Saved php.ini (backup created at php.ini.bak).");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setIniSaving(false);
    }
  };

  const handleToggleExt = async (ext: PhpExtension) => {
    setExtBusy(ext.name);
    try {
      const updated = await api.setPhpExtension(ext.name, !ext.enabled);
      setExtensions(updated);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setExtBusy(null);
    }
  };

  const filteredExts = React.useMemo(() => {
    const q = extSearch.trim().toLowerCase();
    if (!q) return extensions;
    return extensions.filter(
      (e) => e.name.toLowerCase().includes(q) || e.dll_name.toLowerCase().includes(q)
    );
  }, [extensions, extSearch]);

  const filteredSections = React.useMemo(() => {
    if (!phpInfo) return [];
    const q = infoSearch.trim().toLowerCase();
    if (!q) return phpInfo.sections;
    return phpInfo.sections
      .map((sec) => ({
        ...sec,
        entries: sec.entries.filter(
          (e) =>
            sec.section.toLowerCase().includes(q) ||
            e.key.toLowerCase().includes(q) ||
            e.value.toLowerCase().includes(q)
        ),
      }))
      .filter((sec) => sec.entries.length > 0);
  }, [phpInfo, infoSearch]);

  return (
    <ModalFrame
      title="PHP Manager"
      subtitle={config.active_php_version || "No active PHP selected"}
      onClose={onClose}
    >
      <Tabs value={tab} onValueChange={(v) => setTab(v as typeof tab)}>
        <TabsList className="w-full justify-start">
          <TabsTrigger value="versions">Versions</TabsTrigger>
          <TabsTrigger value="settings">php.ini</TabsTrigger>
          <TabsTrigger value="extensions">Extensions</TabsTrigger>
          <TabsTrigger value="info">PHP Info</TabsTrigger>
        </TabsList>

        <TabsContent value="versions" className="space-y-2 text-xs">
          {phpVersions.length === 0 ? (
            <div className="rounded-md border border-dashed border-[#27272a] py-6 text-center text-[#a1a1aa]">
              No PHP installations found in <code>{config.root_path}\bin\php\</code>.
            </div>
          ) : (
            phpVersions.map((php) => (
              <div
                key={php.folder_name}
                className="flex items-center justify-between gap-2 rounded-md border border-[#27272a] bg-[#18181b] px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5">
                    <span className="font-mono font-semibold text-[#fafafa]">
                      PHP {php.version}
                    </span>
                    <Badge variant="outline" className="font-mono">
                      {php.vs_build || "vs?"} {php.arch || ""}
                    </Badge>
                    {php.is_active && (
                      <Badge variant="success">
                        <CheckCircle2 className="h-2.5 w-2.5" />
                        Active
                      </Badge>
                    )}
                  </div>
                  <div className="truncate font-mono text-[10px] text-[#a1a1aa]">{php.path}</div>
                  {!php.compatible_with_apache && php.compatibility_note && (
                    <div className="mt-0.5 flex items-center gap-1 text-[10px] text-[#f59e0b]">
                      <AlertTriangle className="h-3 w-3 shrink-0" />
                      <span>{php.compatibility_note}</span>
                    </div>
                  )}
                </div>

                <Button
                  variant={php.is_active ? "outline" : "default"}
                  size="xs"
                  onClick={async () => {
                    setSwitchingFolder(php.folder_name);
                    try {
                      await onSwitchPhp(php.folder_name);
                      await loadAll();
                    } finally {
                      setSwitchingFolder(null);
                    }
                  }}
                  disabled={
                    php.is_active ||
                    !php.compatible_with_apache ||
                    switchingFolder === php.folder_name
                  }
                >
                  {switchingFolder === php.folder_name
                    ? "Switching..."
                    : php.is_active
                    ? "Active"
                    : "Activate"}
                </Button>
              </div>
            ))
          )}
        </TabsContent>

        <TabsContent value="settings">
          {loadError && !iniSettings ? (
            <div className="rounded-md border border-[#f59e0b]/40 bg-[#18181b] p-3 text-xs text-[#f59e0b]">
              {loadError}
            </div>
          ) : iniSettings ? (
            <form onSubmit={handleSaveIni} className="space-y-3">
              <div className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-2.5 py-1.5 text-[10px]">
                <span className="truncate font-mono text-[#a1a1aa]">{iniSettings.ini_path}</span>
                <span className="ml-2 inline-flex shrink-0 items-center gap-1 text-[#22c55e]">
                  <ShieldCheck className="h-3 w-3" />
                  php.ini.bak
                </span>
              </div>

              <div className="grid grid-cols-2 gap-2.5">
                {(
                  [
                    ["memory_limit", "memory_limit"],
                    ["upload_max_filesize", "upload_max_filesize"],
                    ["post_max_size", "post_max_size"],
                    ["max_execution_time", "max_execution_time"],
                    ["display_errors", "display_errors"],
                    ["date_timezone", "date.timezone"],
                  ] as const
                ).map(([field, label]) => (
                  <div key={field}>
                    <label className="block text-[11px] text-[#a1a1aa]">{label}</label>
                    <input
                      type="text"
                      value={iniSettings[field]}
                      onChange={(e) =>
                        setIniSettings({ ...iniSettings, [field]: e.target.value })
                      }
                      className="mt-0.5 w-full rounded-md border border-[#27272a] bg-[#09090b] px-2.5 py-1 font-mono text-xs text-[#fafafa] focus:border-[#52525b] focus:outline-none"
                    />
                  </div>
                ))}
              </div>

              <div className="flex items-center justify-between pt-1">
                <label className="flex items-center gap-2 text-[11px] text-[#a1a1aa]">
                  <span>session.upload_progress.enabled:</span>
                  <input
                    type="text"
                    value={iniSettings.session_upload_progress_enabled}
                    onChange={(e) =>
                      setIniSettings({
                        ...iniSettings,
                        session_upload_progress_enabled: e.target.value,
                      })
                    }
                    className="w-14 rounded-md border border-[#27272a] bg-[#09090b] px-2 py-0.5 font-mono text-xs text-[#fafafa]"
                  />
                </label>
                <Button type="submit" size="sm" disabled={iniSaving}>
                  <Save className="h-3.5 w-3.5" />
                  {iniSaving ? "Saving..." : "Save php.ini"}
                </Button>
              </div>
            </form>
          ) : null}
        </TabsContent>

        <TabsContent value="extensions" className="space-y-2.5">
          <div className="relative">
            <Search className="absolute left-2.5 top-2 h-3.5 w-3.5 text-[#a1a1aa]" />
            <input
              type="text"
              value={extSearch}
              onChange={(e) => setExtSearch(e.target.value)}
              placeholder="Search extensions (curl, gd, intl, mysqli, pdo_mysql)..."
              className="w-full rounded-md border border-[#27272a] bg-[#09090b] py-1.5 pl-8 pr-3 text-xs text-[#fafafa] placeholder:text-[#52525b] focus:border-[#52525b] focus:outline-none"
            />
          </div>

          {filteredExts.length === 0 ? (
            <div className="py-6 text-center text-xs text-[#a1a1aa]">
              No extensions found in active PHP <code>ext/</code>.
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-2">
              {filteredExts.map((ext) => (
                <div
                  key={ext.dll_name}
                  className="flex items-center justify-between rounded-md border border-[#27272a] bg-[#18181b] px-2.5 py-1.5"
                >
                  <div className="min-w-0 pr-2">
                    <div className="truncate font-mono text-xs font-medium text-[#fafafa]">
                      {ext.name}
                    </div>
                    <div className="truncate font-mono text-[10px] text-[#a1a1aa]">
                      {ext.dll_name}
                    </div>
                  </div>
                  <Switch
                    checked={ext.enabled}
                    disabled={extBusy === ext.name}
                    onCheckedChange={() => handleToggleExt(ext)}
                  />
                </div>
              ))}
            </div>
          )}
        </TabsContent>

        <TabsContent value="info" className="space-y-3">
          <div className="flex items-center gap-2">
            <div className="relative flex-1">
              <Search className="absolute left-2.5 top-2 h-3.5 w-3.5 text-[#a1a1aa]" />
              <input
                type="text"
                value={infoSearch}
                onChange={(e) => setInfoSearch(e.target.value)}
                placeholder="Search php -i directives or modules..."
                className="w-full rounded-md border border-[#27272a] bg-[#09090b] py-1.5 pl-8 pr-3 text-xs text-[#fafafa] placeholder:text-[#52525b] focus:border-[#52525b] focus:outline-none"
              />
            </div>
            <Button variant="outline" size="sm" onClick={loadAll} disabled={loading}>
              <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
              Refresh
            </Button>
          </div>

          {!phpInfo ? (
            <div className="py-6 text-center text-xs text-[#a1a1aa]">
              Activate a PHP version to view <code>php -i</code> and <code>php -m</code>.
            </div>
          ) : (
            <div className="space-y-2.5">
              <div className="rounded-md border border-[#27272a] bg-[#18181b] p-2.5">
                <div className="text-[11px] font-semibold text-[#fafafa]">
                  Loaded Modules ({phpInfo.modules.length})
                </div>
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {phpInfo.modules.map((m) => (
                    <Badge key={m} variant="outline" className="font-mono text-[10px]">
                      {m}
                    </Badge>
                  ))}
                </div>
              </div>

              {filteredSections.map((sec) => (
                <div
                  key={sec.section}
                  className="overflow-hidden rounded-md border border-[#27272a] bg-[#09090b]"
                >
                  <div className="border-b border-[#27272a] bg-[#18181b] px-3 py-1 text-[11px] font-semibold text-[#fafafa]">
                    {sec.section}
                  </div>
                  <div className="divide-y divide-[#27272a]/60">
                    {sec.entries.map((entry, idx) => (
                      <div
                        key={`${entry.key}-${idx}`}
                        className="grid grid-cols-3 gap-2 px-3 py-1 text-[11px]"
                      >
                        <div className="truncate font-mono text-[#a1a1aa]">{entry.key}</div>
                        <div className="col-span-2 break-all font-mono text-[#fafafa]">
                          {entry.value}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </TabsContent>
      </Tabs>
    </ModalFrame>
  );
};

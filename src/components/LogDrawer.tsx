import React from "react";
import { Trash2, X } from "lucide-react";
import type { LogEntry } from "../types";
import { Button } from "./ui/button";
import { ScrollArea } from "./ui/scroll-area";

interface LogDrawerProps {
  logs: LogEntry[];
  onClear: () => void;
  onClose: () => void;
}

export const LogDrawer: React.FC<LogDrawerProps> = ({ logs, onClear, onClose }) => {
  const [filter, setFilter] = React.useState<"all" | "apache" | "mysql">("all");
  const bottomRef = React.useRef<HTMLDivElement | null>(null);

  const filtered = React.useMemo(() => {
    if (filter === "all") return logs;
    return logs.filter((l) => l.service.toLowerCase() === filter);
  }, [logs, filter]);

  React.useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [filtered.length]);

  return (
    <div className="flex h-32 shrink-0 flex-col border-t border-[#27272a] bg-[#09090b] text-[#fafafa]">
      <div className="flex items-center justify-between border-b border-[#27272a] bg-[#0f0f12] px-3 py-1">
        <div className="flex items-center gap-1">
          <span className="mr-1.5 text-[10px] font-semibold uppercase tracking-wider text-[#a1a1aa]">
            Logs
          </span>
          {(["all", "apache", "mysql"] as const).map((tab) => (
            <button
              key={tab}
              onClick={() => setFilter(tab)}
              className={`rounded px-2 py-0.5 text-[10px] font-medium capitalize transition-colors ${
                filter === tab
                  ? "bg-[#fafafa] text-[#09090b]"
                  : "text-[#a1a1aa] hover:bg-[#18181b] hover:text-[#fafafa]"
              }`}
            >
              {tab}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-1">
          <Button variant="ghost" size="xs" onClick={onClear} className="h-5 px-1.5 text-[10px]">
            <Trash2 className="h-3 w-3" />
            Clear
          </Button>
          <Button variant="ghost" size="icon" onClick={onClose} className="h-5 w-5">
            <X className="h-3 w-3" />
          </Button>
        </div>
      </div>

      <ScrollArea className="flex-1 px-3 py-1.5 font-mono text-[11px] leading-snug">
        {filtered.length === 0 ? (
          <div className="py-5 text-center text-[#a1a1aa]">
            No live output yet. Start Apache or MySQL to view logs.
          </div>
        ) : (
          filtered.map((entry, idx) => (
            <div key={idx} className="flex items-start gap-2 py-0.5">
              <span className="shrink-0 text-[#52525b]">{entry.timestamp}</span>
              <span className="w-12 shrink-0 uppercase text-[#a1a1aa]">
                [{entry.service}]
              </span>
              <span
                className={
                  entry.level === "error"
                    ? "break-all text-[#ef4444]"
                    : entry.level === "warn"
                    ? "break-all text-[#f59e0b]"
                    : "break-all text-[#e4e4e7]"
                }
              >
                {entry.message}
              </span>
            </div>
          ))
        )}
        <div ref={bottomRef} />
      </ScrollArea>
    </div>
  );
};

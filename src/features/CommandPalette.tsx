import { useEffect, useMemo, useState } from "react";
import { Command, Play, Plus, Search, Terminal, Trash2 } from "lucide-react";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

interface PaletteItem {
  id: string;
  group: string;
  label: string;
  detail?: string;
  run: () => void;
}

export function CommandPalette() {
  const open = useWorkbenchStore((s) => s.commandPaletteOpen);
  const setOpen = useWorkbenchStore((s) => s.setCommandPaletteOpen);
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const commands = useWorkbenchStore((s) => s.commands);
  const toggleConnect = useWorkbenchStore((s) => s.toggleConnect);
  const addSession = useWorkbenchStore((s) => s.addSession);
  const clearLog = useWorkbenchStore((s) => s.clearLog);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);
  const applyCommandPreset = useWorkbenchStore((s) => s.applyCommandPreset);
  const exportSessionLog = useWorkbenchStore((s) => s.exportSessionLog);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);

  useEffect(() => {
    if (open) {
      setQuery("");
      setCursor(0);
    }
  }, [open]);

  const items = useMemo<PaletteItem[]>(() => {
    const base: PaletteItem[] = [
      {
        id: "act-connect",
        group: "操作",
        label: session.status === "connected" ? "断开当前串口连接" : `连接 ${session.port || "串口"}`,
        detail: "F5",
        run: () => void toggleConnect(session.id),
      },
      {
        id: "act-new-tab",
        group: "操作",
        label: "新建串口会话标签页",
        detail: "Ctrl+T",
        run: () => addSession(),
      },
      {
        id: "act-clear",
        group: "操作",
        label: "清空当前会话终端记录",
        run: () => void clearLog(session.id),
      },
      {
        id: "act-export-all",
        group: "操作",
        label: "导出完整 TX/RX 记录 (.txt)",
        run: () => void exportSessionLog(session.id, "all"),
      },
      {
        id: "act-export-bin",
        group: "操作",
        label: "导出 RX 原始二进制 (.bin)",
        run: () => void exportSessionLog(session.id, "rx-raw"),
      },
      {
        id: "act-panel-ports",
        group: "视图",
        label: "切换「串口与参数」侧栏",
        detail: "Alt+1",
        run: () => toggleLeftPanel("ports"),
      },
      {
        id: "act-panel-commands",
        group: "视图",
        label: "切换「指令库与预设」侧栏",
        detail: "Alt+2",
        run: () => toggleLeftPanel("commands"),
      },
      {
        id: "act-panel-transfer",
        group: "视图",
        label: "切换「文件与抓包」侧栏",
        detail: "Alt+3",
        run: () => toggleLeftPanel("transfer"),
      },
      {
        id: "act-panel-inspector",
        group: "视图",
        label: "切换「帧字节检查器」侧栏",
        detail: "Alt+5",
        run: () => toggleRightPanel("inspector"),
      },
    ];

    const presetItems: PaletteItem[] = commands.map((cmd) => ({
      id: `preset-${cmd.id}`,
      group: `指令 · ${cmd.group}`,
      label: cmd.name,
      detail: cmd.payload,
      run: () => void applyCommandPreset(session.id, cmd, session.status === "connected"),
    }));

    const all = [...base, ...presetItems];
    const q = query.trim().toLowerCase();
    if (!q) return all;
    return all.filter(
      (i) =>
        i.label.toLowerCase().includes(q) ||
        i.group.toLowerCase().includes(q) ||
        (i.detail?.toLowerCase().includes(q) ?? false)
    );
  }, [
    session,
    commands,
    query,
    toggleConnect,
    addSession,
    clearLog,
    exportSessionLog,
    toggleLeftPanel,
    toggleRightPanel,
    applyCommandPreset,
  ]);

  useEffect(() => {
    setCursor(0);
  }, [query]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/45 flex items-start justify-center pt-[12vh]"
      onClick={() => setOpen(false)}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-[540px] max-w-[92vw] rounded-[10px] bg-[#25262b] border border-[#393b40] shadow-2xl overflow-hidden"
      >
        <div className="h-[42px] px-3 flex items-center gap-2 border-b border-[#32343a]">
          <Search className="w-4 h-4 text-[#868a91]" />
          <input
            type="text"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                setOpen(false);
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setCursor((c) => Math.min(items.length - 1, c + 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setCursor((c) => Math.max(0, c - 1));
              } else if (e.key === "Enter" && items[cursor]) {
                e.preventDefault();
                items[cursor].run();
                setOpen(false);
              }
            }}
            placeholder="随处搜索操作、面板或已保存指令..."
            className="flex-1 bg-transparent text-[13px] text-[#dfe1e5] focus:outline-none placeholder:text-[#6f737a]"
          />
          <span className="px-1.5 py-0.5 rounded bg-[#18181a] border border-[#32343a] text-[10px] font-mono-ide text-[#868a91]">
            ESC
          </span>
        </div>

        <div className="max-h-[340px] overflow-y-auto py-1">
          {items.length === 0 ? (
            <div className="py-8 text-center text-[12px] text-[#868a91]">
              没有匹配的操作或指令
            </div>
          ) : (
            items.map((item, idx) => {
              const active = idx === cursor;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setCursor(idx)}
                  onClick={() => {
                    item.run();
                    setOpen(false);
                  }}
                  className={`w-full px-3 py-2 flex items-center justify-between gap-3 text-left text-[12px] cursor-pointer ${
                    active ? "bg-[#2e436e] text-white" : "text-[#dfe1e5]"
                  }`}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    {item.id.startsWith("preset-") ? (
                      <Terminal className="w-3.5 h-3.5 text-[#6aab73] shrink-0" />
                    ) : item.id === "act-connect" ? (
                      <Play className="w-3.5 h-3.5 text-[#6aab73] shrink-0" />
                    ) : item.id === "act-new-tab" ? (
                      <Plus className="w-3.5 h-3.5 text-[#6b9bfa] shrink-0" />
                    ) : item.id === "act-clear" ? (
                      <Trash2 className="w-3.5 h-3.5 text-[#cf8e6d] shrink-0" />
                    ) : (
                      <Command className="w-3.5 h-3.5 text-[#868a91] shrink-0" />
                    )}
                    <span className="truncate">{item.label}</span>
                    <span className="text-[10px] text-[#868a91] shrink-0">
                      {item.group}
                    </span>
                  </div>
                  {item.detail && (
                    <span className="font-mono-ide text-[11px] text-[#9da0a8] truncate max-w-[180px] shrink-0">
                      {item.detail}
                    </span>
                  )}
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}

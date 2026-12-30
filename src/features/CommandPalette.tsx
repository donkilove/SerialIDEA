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
  const plotterOpen = useWorkbenchStore((s) => s.plotterOpen);
  const setPlotterOpen = useWorkbenchStore((s) => s.setPlotterOpen);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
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
        id: "act-dir-all",
        group: "视图",
        label: "终端显示全部方向 (TX + RX)",
        run: () => updateSession(session.id, { directionFilter: "all" }),
      },
      {
        id: "act-dir-rx",
        group: "视图",
        label: "终端只看接收 (仅 RX)",
        run: () => updateSession(session.id, { directionFilter: "rx" }),
      },
      {
        id: "act-dir-tx",
        group: "视图",
        label: "终端只看发送 (仅 TX)",
        run: () => updateSession(session.id, { directionFilter: "tx" }),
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
      {
        id: "act-panel-plotter",
        group: "视图",
        label: plotterOpen ? "隐藏「实时波形示波器」" : "打开「实时波形示波器」",
        detail: "Alt+6",
        run: () => setPlotterOpen(!plotterOpen),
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
    plotterOpen,
    setPlotterOpen,
    updateSession,
    applyCommandPreset,
  ]);

  useEffect(() => {
    setCursor(0);
  }, [query]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 flex items-start justify-center pt-[12vh]"
      onClick={() => setOpen(false)}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-[580px] max-w-[92vw] rounded-[10px] bg-[#2a2d34] border border-[#4b505d] shadow-2xl overflow-hidden"
      >
        <div className="h-[46px] px-3.5 flex items-center gap-2.5 border-b border-[#3c414d]">
          <Search className="w-4 h-4 text-[#aeb4c0]" />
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
            className="flex-1 bg-transparent text-[14px] text-[#f0f2f6] focus:outline-none placeholder:text-[#8e95a3]"
          />
          <span className="px-2 py-0.5 rounded bg-[#1d1f23] border border-[#434856] text-[11px] font-mono-ide text-[#aeb4c0]">
            ESC
          </span>
        </div>

        <div className="max-h-[360px] overflow-y-auto py-1.5">
          {items.length === 0 ? (
            <div className="py-8 text-center text-[13px] text-[#aeb4c0]">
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
                  className={`w-full px-3.5 py-2.5 flex items-center justify-between gap-3 text-left text-[13px] cursor-pointer ${
                    active ? "bg-[#2f4b7c] text-white" : "text-[#f0f2f6]"
                  }`}
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    {item.id.startsWith("preset-") ? (
                      <Terminal className="w-4 h-4 text-[#66e098] shrink-0" />
                    ) : item.id === "act-connect" ? (
                      <Play className="w-4 h-4 text-[#66e098] shrink-0" />
                    ) : item.id === "act-new-tab" ? (
                      <Plus className="w-4 h-4 text-[#7cc0ff] shrink-0" />
                    ) : item.id === "act-clear" ? (
                      <Trash2 className="w-4 h-4 text-[#f5b971] shrink-0" />
                    ) : (
                      <Command className="w-4 h-4 text-[#aeb4c0] shrink-0" />
                    )}
                    <span className="truncate">{item.label}</span>
                    <span
                      className={`text-[11.5px] shrink-0 ${
                        active ? "text-[#cfe0ff]" : "text-[#9aa1ae]"
                      }`}
                    >
                      {item.group}
                    </span>
                  </div>
                  {item.detail && (
                    <span
                      className={`font-mono-ide text-[12px] truncate max-w-[200px] shrink-0 ${
                        active ? "text-[#e5eeff]" : "text-[#aeb4c0]"
                      }`}
                    >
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

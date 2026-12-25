import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDownToLine,
  Clock,
  Copy,
  Download,
  Radio,
  Search,
  Snowflake,
  Trash2,
  X,
} from "lucide-react";
import { formatPacketText } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";
import type { DataMode } from "../types/serial";

export function TerminalView() {
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const clearLog = useWorkbenchStore((s) => s.clearLog);
  const toggleFreeze = useWorkbenchStore((s) => s.toggleFreeze);
  const copyLog = useWorkbenchStore((s) => s.copyLog);
  const exportSessionLog = useWorkbenchStore((s) => s.exportSessionLog);
  const toggleCapture = useWorkbenchStore((s) => s.toggleCapture);
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);
  const rightPanel = useWorkbenchStore((s) => s.rightPanel);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const [exportOpen, setExportOpen] = useState(false);

  const rawRows = session.frozenPackets ?? session.packets;
  const query = session.searchQuery.trim().toLowerCase();

  const rows = useMemo(() => {
    if (!query) return rawRows;
    return rawRows.filter((pkt) => {
      const text = formatPacketText(pkt.bytes, session.viewMode).toLowerCase();
      return text.includes(query) || pkt.time.toLowerCase().includes(query);
    });
  }, [rawRows, query, session.viewMode]);

  const scrollParentRef = useRef<HTMLDivElement>(null);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => 24,
    overscan: 20,
  });

  useEffect(() => {
    if (session.follow && !session.frozenPackets && rows.length > 0) {
      virtualizer.scrollToIndex(rows.length - 1, { align: "end" });
    }
  }, [rows.length, session.follow, session.frozenPackets, virtualizer]);

  const connected = session.status === "connected";
  const frozen = session.frozenPackets !== null;

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      {/* Slim Terminal Action Toolbar */}
      <div className="h-[32px] shrink-0 px-2.5 flex items-center justify-between gap-2 bg-[#1e1f22] border-b border-[#2b2d30] select-none">
        {/* Left: View mode segmented control + display toggles */}
        <div className="flex items-center gap-1.5 min-w-0">
          <div className="flex items-center p-0.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30]">
            {(
              [
                ["UTF-8", "T"],
                ["HEX", "H"],
                ["DEC", "D"],
              ] as [string, DataMode][]
            ).map(([label, mode]) => (
              <button
                key={mode}
                type="button"
                onClick={() => updateSession(session.id, { viewMode: mode }, true)}
                className={`h-[20px] px-2 rounded-[4px] text-[11px] font-mono-ide transition-colors cursor-pointer ${
                  session.viewMode === mode
                    ? "bg-[#2e436e] text-white"
                    : "text-[#868a91] hover:text-[#dfe1e5]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <div className="h-[14px] w-[1px] bg-[#2b2d30]" />

          <ToolbarToggle
            active={session.showTime}
            title="显示/隐藏时间戳"
            onClick={() =>
              updateSession(session.id, { showTime: !session.showTime }, true)
            }
          >
            <Clock className="w-3.5 h-3.5" />
            <span>时间</span>
          </ToolbarToggle>

          <ToolbarToggle
            active={session.follow}
            title="自动滚动到最新记录"
            onClick={() =>
              updateSession(session.id, { follow: !session.follow }, true)
            }
          >
            <ArrowDownToLine className="w-3.5 h-3.5" />
            <span>滚动</span>
          </ToolbarToggle>

          <ToolbarToggle
            active={frozen}
            accent="amber"
            title="冻结显示快照（后台仍持续接收和计数）"
            onClick={() => toggleFreeze(session.id)}
          >
            <Snowflake className="w-3.5 h-3.5" />
            <span>{frozen ? "已冻结" : "冻结"}</span>
          </ToolbarToggle>

          <ToolbarToggle
            active={session.searchOpen}
            title="过滤日志 (Ctrl+F)"
            onClick={() =>
              updateSession(session.id, {
                searchOpen: !session.searchOpen,
                searchQuery: session.searchOpen ? "" : session.searchQuery,
              })
            }
          >
            <Search className="w-3.5 h-3.5" />
          </ToolbarToggle>
        </div>

        {/* Right: Count + Capture + Copy + Export + Clear */}
        <div className="flex items-center gap-1 shrink-0">
          <span className="text-[11px] font-mono-ide text-[#6f737a] mr-1">
            {rows.length} 帧
          </span>

          <button
            type="button"
            disabled={!connected}
            onClick={() => void toggleCapture(session.id)}
            title={session.captureActive ? "停止 RX 写盘" : "开启 RX 持续写入 .bin"}
            className={`h-[22px] px-2 rounded-[4px] flex items-center gap-1 text-[11px] transition-colors cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed ${
              session.captureActive
                ? "bg-[#3b2d1f] text-[#cf8e6d]"
                : "text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5]"
            }`}
          >
            <Radio
              className={`w-3 h-3 ${session.captureActive ? "animate-pulse" : ""}`}
            />
            <span>{session.captureActive ? "停止写盘" : "写盘"}</span>
          </button>

          <button
            type="button"
            onClick={() => void copyLog(session.id)}
            title="复制当前可见记录"
            className="w-[24px] h-[22px] rounded-[4px] flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
          >
            <Copy className="w-3.5 h-3.5" />
          </button>

          {/* Export dropdown */}
          <div className="relative">
            <button
              type="button"
              onClick={() => setExportOpen((v) => !v)}
              title="导出记录"
              className="w-[24px] h-[22px] rounded-[4px] flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
            </button>
            {exportOpen && (
              <>
                <div
                  className="fixed inset-0 z-40"
                  onClick={() => setExportOpen(false)}
                />
                <div className="absolute right-0 top-[26px] z-50 w-[186px] rounded-[7px] bg-[#25262b] border border-[#393b40] shadow-2xl py-1 text-[11px]">
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "all");
                    }}
                    className="w-full px-3 py-1.5 text-left text-[#dfe1e5] hover:bg-[#2e436e]/60 cursor-pointer"
                  >
                    保存完整 TX/RX 记录 (.txt)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "rx-text");
                    }}
                    className="w-full px-3 py-1.5 text-left text-[#dfe1e5] hover:bg-[#2e436e]/60 cursor-pointer"
                  >
                    仅保存 RX 文本 (.txt)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "rx-raw");
                    }}
                    className="w-full px-3 py-1.5 text-left text-[#dfe1e5] hover:bg-[#2e436e]/60 cursor-pointer"
                  >
                    仅保存 RX 原始字节 (.bin)
                  </button>
                </div>
              </>
            )}
          </div>

          <button
            type="button"
            onClick={() => void clearLog(session.id)}
            title="清空终端记录与计数"
            className="w-[24px] h-[22px] rounded-[4px] flex items-center justify-center text-[#868a91] hover:bg-[#3c2427] hover:text-[#f75464] cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Inline Search Filter Bar */}
      {session.searchOpen && (
        <div className="h-[30px] shrink-0 px-3 flex items-center gap-2 bg-[#1b1c1f] border-b border-[#2b2d30]">
          <Search className="w-3.5 h-3.5 text-[#868a91]" />
          <input
            type="text"
            autoFocus
            value={session.searchQuery}
            onChange={(e) =>
              updateSession(session.id, { searchQuery: e.target.value })
            }
            placeholder="在当前会话日志中按内容或时间戳过滤..."
            className="flex-1 bg-transparent text-[12px] text-[#dfe1e5] focus:outline-none placeholder:text-[#6f737a]"
          />
          <span className="text-[10px] font-mono-ide text-[#868a91]">
            {rows.length} / {rawRows.length}
          </span>
          <button
            type="button"
            onClick={() =>
              updateSession(session.id, { searchOpen: false, searchQuery: "" })
            }
            className="p-0.5 rounded text-[#868a91] hover:bg-[#2b2d30] hover:text-white cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Main Log Viewport */}
      <div
        ref={scrollParentRef}
        className="flex-1 min-h-0 overflow-auto bg-[#1e1f22] px-2 py-1.5"
      >
        {rows.length === 0 ? (
          /* OpenIDEA-inspired serene empty state with shortcut hints */
          <div className="h-full flex flex-col items-center justify-center select-none">
            <div className="space-y-2.5 text-[12px] text-[#868a91]">
              <div className="text-center text-[13px] text-[#bcbec4] mb-3 font-medium">
                {frozen
                  ? "终端视图已冻结"
                  : connected
                    ? `${session.port} 已就绪，等待串口数据`
                    : session.port
                      ? `已选择 ${session.port}，点击右上角「连接」或按 F5 开始`
                      : "未检测到硬件串口，请接入 USB 转串口设备"}
              </div>
              <HintRow label="连接 / 断开当前串口" shortcut="F5" />
              <HintRow label="打开快捷命令面板" shortcut="Ctrl+K" />
              <HintRow label="终端日志过滤" shortcut="Ctrl+F" />
              <HintRow label="新建串口会话标签" shortcut="Ctrl+T" />
              <HintRow label="切换串口 / 指令 / 传输面板" shortcut="Alt+1 / 2 / 3" />
            </div>
          </div>
        ) : (
          <div
            style={{
              height: `${virtualizer.getTotalSize()}px`,
              width: "100%",
              position: "relative",
            }}
          >
            {virtualizer.getVirtualItems().map((vRow) => {
              const pkt = rows[vRow.index];
              const selected = pkt.id === session.selectedPacketId;
              const body = formatPacketText(pkt.bytes, session.viewMode);
              return (
                <div
                  key={pkt.id}
                  onClick={() => {
                    updateSession(session.id, { selectedPacketId: pkt.id });
                    if (rightPanel !== "inspector") {
                      toggleRightPanel("inspector");
                    }
                  }}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: `${vRow.size}px`,
                    transform: `translateY(${vRow.start}px)`,
                  }}
                  className={`px-2 rounded-[4px] flex items-center gap-2.5 font-mono-ide text-[12.5px] whitespace-nowrap cursor-pointer transition-colors ${
                    selected
                      ? "bg-[#2e436e]/55"
                      : "hover:bg-[#26282e]"
                  }`}
                >
                  {session.showTime && (
                    <span className="w-[86px] shrink-0 text-[11.5px] text-[#6f737a]">
                      {pkt.time}
                    </span>
                  )}
                  <span
                    className={`w-[24px] shrink-0 text-[11px] font-semibold ${
                      pkt.tx ? "text-[#cf8e6d]" : "text-[#6b9bfa]"
                    }`}
                  >
                    {pkt.tx ? "TX" : "RX"}
                  </span>
                  <span
                    className={`min-w-0 truncate select-text ${
                      pkt.tx ? "text-[#dfc3b1]" : "text-[#dfe1e5]"
                    }`}
                  >
                    {body}
                  </span>
                  <span className="ml-auto text-[10px] text-[#5a5d64] shrink-0">
                    {pkt.bytes.length}B
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

function ToolbarToggle({
  active,
  accent = "blue",
  title,
  onClick,
  children,
}: {
  active: boolean;
  accent?: "blue" | "amber";
  title: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  const activeStyle =
    accent === "amber"
      ? "bg-[#3b2d1f] text-[#cf8e6d]"
      : "bg-[#2b2d30] text-[#dfe1e5]";
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className={`h-[22px] px-1.5 rounded-[4px] flex items-center gap-1 text-[11px] transition-colors cursor-pointer ${
        active ? activeStyle : "text-[#868a91] hover:bg-[#25262b] hover:text-[#bcbec4]"
      }`}
    >
      {children}
    </button>
  );
}

function HintRow({ label, shortcut }: { label: string; shortcut: string }) {
  return (
    <div className="flex items-center justify-center gap-3">
      <span className="text-[#868a91] w-[170px] text-right">{label}</span>
      <span className="w-[110px] text-left font-mono-ide text-[11px] text-[#dfe1e5]">
        {shortcut}
      </span>
    </div>
  );
}

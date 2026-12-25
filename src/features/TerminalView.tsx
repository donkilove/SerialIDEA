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
import { formatAsciiPreview, formatPacketText } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";
import type { ViewMode } from "../types/serial";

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
  const setFraming = useWorkbenchStore((s) => s.setFraming);
  const rightPanel = useWorkbenchStore((s) => s.rightPanel);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const [exportOpen, setExportOpen] = useState(false);

  const rawRows = session.frozenPackets ?? session.packets;
  const query = session.searchQuery.trim().toLowerCase();

  const rows = useMemo(() => {
    if (!query) return rawRows;
    return rawRows.filter((pkt) => {
      const text = formatPacketText(
        pkt.bytes,
        session.viewMode,
        session.textEncoding
      ).toLowerCase();
      return text.includes(query) || pkt.time.toLowerCase().includes(query);
    });
  }, [rawRows, query, session.viewMode, session.textEncoding]);

  const scrollParentRef = useRef<HTMLDivElement>(null);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => 28,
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
      {/* Terminal Action Toolbar */}
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between gap-2 bg-[#24262c] border-b border-[#383c46] select-none">
        {/* Left: View mode segmented control + display toggles */}
        <div className="flex items-center gap-2 min-w-0">
          <div className="flex items-center p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
            {(
              [
                ["文本", "T"],
                ["HEX", "H"],
                ["HEX+ASCII", "S"],
                ["DEC", "D"],
              ] as [string, ViewMode][]
            ).map(([label, mode]) => (
              <button
                key={mode}
                type="button"
                onClick={() => updateSession(session.id, { viewMode: mode }, true)}
                className={`h-[24px] px-2.5 rounded-[4px] text-[12px] font-mono-ide font-medium transition-colors cursor-pointer ${
                  session.viewMode === mode
                    ? "bg-[#35568f] text-white"
                    : "text-[#aeb4c0] hover:text-white"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {session.viewMode === "T" && (
            <button
              type="button"
              onClick={() =>
                updateSession(
                  session.id,
                  {
                    textEncoding:
                      session.textEncoding === "utf-8" ? "gb18030" : "utf-8",
                  },
                  true
                )
              }
              title="切换文本解码字符集（UTF-8 / GB18030 兼容 GBK）"
              className="h-[26px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[11.5px] font-mono-ide text-[#e2e5ec] hover:border-[#5590ff] cursor-pointer"
            >
              {session.textEncoding === "gb18030" ? "GBK" : "UTF-8"}
            </button>
          )}

          <div className="h-[16px] w-[1px] bg-[#383c46]" />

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
            <span>过滤</span>
          </ToolbarToggle>

          <div className="h-[16px] w-[1px] bg-[#383c46]" />

          <select
            aria-label="接收分帧模式"
            title="接收分帧方式：按换行符 \\n 切行、按空闲超时合并二进制帧，或原始直出"
            value={
              session.frameMode === "N"
                ? "N"
                : session.frameMode === "R" || session.frameTimeoutMs === 0
                  ? "R"
                  : `I:${session.frameTimeoutMs}`
            }
            onChange={(e) => {
              const val = e.target.value;
              if (val === "N") {
                void setFraming(session.id, "N", session.frameTimeoutMs);
              } else if (val === "R") {
                void setFraming(session.id, "R", session.frameTimeoutMs);
              } else {
                const ms = Number(val.slice(2)) || 20;
                void setFraming(session.id, "I", ms);
              }
            }}
            className="h-[26px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[12px] font-mono-ide text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none cursor-pointer"
          >
            <option value="N" className="bg-[#2a2d34]">
              分帧: 换行 (\n)
            </option>
            <option value="I:10" className="bg-[#2a2d34]">
              合包: 10ms
            </option>
            <option value="I:20" className="bg-[#2a2d34]">
              合包: 20ms
            </option>
            <option value="I:50" className="bg-[#2a2d34]">
              合包: 50ms
            </option>
            <option value="I:100" className="bg-[#2a2d34]">
              合包: 100ms
            </option>
            <option value="I:200" className="bg-[#2a2d34]">
              合包: 200ms
            </option>
            <option value="I:500" className="bg-[#2a2d34]">
              合包: 500ms
            </option>
            <option value="R" className="bg-[#2a2d34]">
              分帧: 原始直出
            </option>
          </select>
        </div>

        {/* Right: Count + Capture + Copy + Export + Clear */}
        <div className="flex items-center gap-1.5 shrink-0">
          <span className="text-[12px] font-mono-ide text-[#aeb4c0] mr-1">
            {rows.length} 帧
          </span>

          <button
            type="button"
            disabled={!connected}
            onClick={() => void toggleCapture(session.id)}
            title={session.captureActive ? "停止 RX 写盘" : "开启 RX 持续写入 .bin"}
            className={`h-[26px] px-2.5 rounded-[5px] flex items-center gap-1.5 text-[12px] transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed ${
              session.captureActive
                ? "bg-[#463421] text-[#f5b971] border border-[#7a5a36]"
                : "text-[#c5cad4] hover:bg-[#313540] hover:text-white"
            }`}
          >
            <Radio
              className={`w-3.5 h-3.5 ${session.captureActive ? "animate-pulse" : ""}`}
            />
            <span>{session.captureActive ? "停止写盘" : "写盘"}</span>
          </button>

          <button
            type="button"
            onClick={() => void copyLog(session.id)}
            title="复制当前可见记录"
            className="w-[28px] h-[26px] rounded-[5px] flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white cursor-pointer"
          >
            <Copy className="w-4 h-4" />
          </button>

          {/* Export dropdown */}
          <div className="relative">
            <button
              type="button"
              onClick={() => setExportOpen((v) => !v)}
              title="导出记录"
              className="w-[28px] h-[26px] rounded-[5px] flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white cursor-pointer"
            >
              <Download className="w-4 h-4" />
            </button>
            {exportOpen && (
              <>
                <div
                  className="fixed inset-0 z-40"
                  onClick={() => setExportOpen(false)}
                />
                <div className="absolute right-0 top-[30px] z-50 w-[210px] rounded-[7px] bg-[#2a2d34] border border-[#4b505d] shadow-2xl py-1 text-[12.5px]">
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "all");
                    }}
                    className="w-full px-3 py-2 text-left text-[#f0f2f6] hover:bg-[#2f4b7c]/70 cursor-pointer"
                  >
                    保存完整 TX/RX 记录 (.txt)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "rx-text");
                    }}
                    className="w-full px-3 py-2 text-left text-[#f0f2f6] hover:bg-[#2f4b7c]/70 cursor-pointer"
                  >
                    仅保存 RX 文本 (.txt)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setExportOpen(false);
                      void exportSessionLog(session.id, "rx-raw");
                    }}
                    className="w-full px-3 py-2 text-left text-[#f0f2f6] hover:bg-[#2f4b7c]/70 cursor-pointer"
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
            className="w-[28px] h-[26px] rounded-[5px] flex items-center justify-center text-[#c5cad4] hover:bg-[#4a262c] hover:text-[#ff8a95] cursor-pointer"
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Inline Search Filter Bar */}
      {session.searchOpen && (
        <div className="h-[34px] shrink-0 px-3 flex items-center gap-2 bg-[#202228] border-b border-[#383c46]">
          <Search className="w-4 h-4 text-[#aeb4c0]" />
          <input
            type="text"
            autoFocus
            value={session.searchQuery}
            onChange={(e) =>
              updateSession(session.id, { searchQuery: e.target.value })
            }
            placeholder="在当前会话日志中按内容或时间戳过滤..."
            className="flex-1 bg-transparent text-[13px] text-[#f0f2f6] focus:outline-none placeholder:text-[#8e95a3]"
          />
          <span className="text-[12px] font-mono-ide text-[#aeb4c0]">
            {rows.length} / {rawRows.length}
          </span>
          <button
            type="button"
            onClick={() =>
              updateSession(session.id, { searchOpen: false, searchQuery: "" })
            }
            className="p-1 rounded text-[#aeb4c0] hover:bg-[#313540] hover:text-white cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      )}

      {/* Main Log Viewport */}
      <div
        ref={scrollParentRef}
        className="flex-1 min-h-0 overflow-auto bg-[#202227] px-2.5 py-2"
      >
        {rows.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center select-none">
            <div className="space-y-3 text-[13px]">
              <div className="text-center text-[15px] text-[#f0f2f6] mb-4 font-medium">
                {frozen
                  ? "终端视图已冻结"
                  : session.status === "reconnecting"
                    ? `等待 ${session.port} 重新接入并自动重连...`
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
              <HintRow label="载入 / 直发槽位 1–8" shortcut="Ctrl+(Shift)+1..8" />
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
              const isSplit = session.viewMode === "S";
              const body = isSplit
                ? formatPacketText(pkt.bytes, "H")
                : formatPacketText(
                    pkt.bytes,
                    session.viewMode,
                    session.textEncoding
                  );
              const ascii = isSplit ? formatAsciiPreview(pkt.bytes) : null;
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
                  className={`px-2.5 rounded-[5px] flex items-center gap-3 font-mono-ide text-[14px] whitespace-nowrap cursor-pointer transition-colors ${
                    selected
                      ? "bg-[#2f4b7c]/75"
                      : "hover:bg-[#2b2e37]"
                  }`}
                >
                  {session.showTime && (
                    <span className="w-[96px] shrink-0 text-[12.5px] text-[#9aa1ae]">
                      {pkt.time}
                    </span>
                  )}
                  <span
                    className={`w-[28px] shrink-0 text-[12.5px] font-semibold ${
                      pkt.tx ? "text-[#f5b971]" : "text-[#7cc0ff]"
                    }`}
                  >
                    {pkt.tx ? "TX" : "RX"}
                  </span>
                  <span
                    className={`min-w-0 truncate select-text ${
                      isSplit ? "flex-1" : ""
                    } ${pkt.tx ? "text-[#f7dfc0]" : "text-[#f2f4f8]"}`}
                  >
                    {body}
                  </span>
                  {isSplit && ascii !== null && (
                    <span
                      className={`w-[210px] shrink-0 pl-3 border-l border-[#383c46] truncate select-text text-[13px] ${
                        pkt.tx ? "text-[#e5c294]" : "text-[#9fd0ff]"
                      }`}
                      title={ascii}
                    >
                      {ascii}
                    </span>
                  )}
                  <span className="ml-auto text-[11.5px] text-[#8e95a3] shrink-0">
                    {pkt.bytes.length} B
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
      ? "bg-[#463421] text-[#f5b971] border border-[#7a5a36]"
      : "bg-[#313644] text-white border border-[#495064]";
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className={`h-[26px] px-2 rounded-[5px] flex items-center gap-1.5 text-[12px] border transition-colors cursor-pointer ${
        active
          ? activeStyle
          : "border-transparent text-[#b4bac6] hover:bg-[#2e313a] hover:text-white"
      }`}
    >
      {children}
    </button>
  );
}

function HintRow({ label, shortcut }: { label: string; shortcut: string }) {
  return (
    <div className="flex items-center justify-center gap-4">
      <span className="text-[#aeb4c0] w-[190px] text-right">{label}</span>
      <span className="w-[128px] text-left font-mono-ide text-[12.5px] text-[#e2e6ef] bg-[#2a2d35] border border-[#3c414d] px-2 py-0.5 rounded-[4px]">
        {shortcut}
      </span>
    </div>
  );
}

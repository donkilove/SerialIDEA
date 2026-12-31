import { AlertTriangle, Radio } from "lucide-react";
import { formatBytes, formatRate } from "../lib/format";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";

const ENDINGS = ["无", "CRLF", "LF", "CR"] as const;
const FLOW_LABEL = { N: "无流控", H: "RTS/CTS", S: "XON/XOFF" } as const;
const VIEW_LABEL = { T: "UTF-8", H: "HEX", S: "HEX+ASCII", D: "DEC" } as const;

export function StatusBar() {
  const session = useActiveSession((s) => ({
    id: s.id,
    port: s.port,
    baud: s.baud,
    bits: s.bits,
    stop: s.stop,
    parity: s.parity,
    flow: s.flow,
    status: s.status,
    captureActive: s.captureActive,
    autoReplyEnabled: s.autoReplyEnabled,
    sequenceRunning: s.sequenceRunning,
    lost: s.lost,
    expired: s.expired,
    rx: s.rx,
    tx: s.tx,
    rxRate: s.rxRate,
    txRate: s.txRate,
    follow: s.follow,
    viewMode: s.viewMode,
    textEncoding: s.textEncoding,
    ending: s.ending,
    frameMode: s.frameMode,
    frameTimeoutMs: s.frameTimeoutMs,
  }));
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const toast = useWorkbenchStore((s) => s.toast);

  const connected = session.status === "connected";
  const opening = session.status === "opening";
  const reconnecting = session.status === "reconnecting";

  return (
    <footer className="h-[28px] shrink-0 bg-[#1d1f23] border-t border-[#2d3038] px-3 flex items-center justify-between text-[12px] text-[#b4bac6] select-none">
      {/* Left: Connection state & port summary */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-1.5 shrink-0">
          <span
            className={`w-2 h-2 rounded-full ${
              connected
                ? "bg-[#5cd68d]"
                : opening || reconnecting
                  ? "bg-[#f5b971] animate-pulse"
                  : "bg-[#7f8694]"
            }`}
          />
          <span
            className={
              connected
                ? "text-[#f0f2f6] font-medium"
                : reconnecting
                  ? "text-[#f5b971] font-medium"
                  : "text-[#b4bac6]"
            }
          >
            {connected
              ? "已连接"
              : reconnecting
                ? "等待设备回归"
                : opening
                  ? "连接中"
                  : "未连接"}
          </span>
        </div>

        <span className="text-[#4b505d]">|</span>

        <span className="font-mono-ide text-[12px] text-[#c5cad4] truncate">
          {session.port
            ? `${session.port} · ${session.baud} ${session.bits}${session.parity}${session.stop} · ${FLOW_LABEL[session.flow]}`
            : "等待硬件串口"}
        </span>

        {session.captureActive && (
          <span className="flex items-center gap-1 text-[#f5b971] shrink-0">
            <Radio className="w-3.5 h-3.5 animate-pulse" />
            <span>写盘中</span>
          </span>
        )}

        {session.autoReplyEnabled && (
          <span className="flex items-center gap-1 text-[#66e098] shrink-0">
            <span className="w-1.5 h-1.5 rounded-full bg-[#66e098] animate-pulse" />
            <span>自动应答</span>
          </span>
        )}

        {session.sequenceRunning && (
          <span className="flex items-center gap-1 text-[#7cc0ff] shrink-0">
            <span className="w-1.5 h-1.5 rounded-full bg-[#7cc0ff] animate-pulse" />
            <span>序列运行中</span>
          </span>
        )}

        {(session.lost > 0 || session.expired > 0) && (
          <span className="flex items-center gap-1 text-[#f5b971] shrink-0">
            <AlertTriangle className="w-3.5 h-3.5" />
            <span>
              丢弃 {formatBytes(session.lost)} · 截断 {session.expired}
            </span>
          </span>
        )}

        {toast && (
          <span
            className={`truncate font-medium ${
              toast.tone === "error"
                ? "text-[#ff828e]"
                : toast.tone === "success"
                  ? "text-[#66e098]"
                  : "text-[#7cc0ff]"
            }`}
          >
            · {toast.text}
          </span>
        )}
      </div>

      {/* Right: Metrics & quick IDE status indicators */}
      <div className="flex items-center gap-3 shrink-0 font-mono-ide text-[12px]">
        <span className="text-[#7cc0ff]" title="已接收字节与实时速率">
          ↓ {formatBytes(session.rx)}
          {connected && session.rxRate > 0 ? ` (${formatRate(session.rxRate)})` : ""}
        </span>
        <span className="text-[#f5b971]" title="已发送字节与实时速率">
          ↑ {formatBytes(session.tx)}
          {connected && session.txRate > 0 ? ` (${formatRate(session.txRate)})` : ""}
        </span>

        <span className="text-[#4b505d]">|</span>

        <button
          type="button"
          onClick={() =>
            updateSession(session.id, { follow: !session.follow }, true)
          }
          className={`px-1.5 py-0.5 rounded hover:bg-[#313540] cursor-pointer ${
            session.follow ? "text-[#f0f2f6]" : "text-[#8e95a3]"
          }`}
          title="切换自动滚动"
        >
          {session.follow ? "Follow" : "Manual"}
        </button>

        <span className="text-[#d4d8e1]">
          {session.viewMode === "T"
            ? session.textEncoding === "gb18030"
              ? "GBK"
              : "UTF-8"
            : VIEW_LABEL[session.viewMode]}
        </span>
        <span className="text-[#d4d8e1]">{ENDINGS[session.ending]}</span>
        <span
          className="text-[#b4bac6]"
          title="接收分帧模式"
        >
          {session.frameMode === "N"
            ? "\\n"
            : session.frameMode === "R" || session.frameTimeoutMs === 0
              ? "Raw"
              : `${session.frameTimeoutMs}ms`}
        </span>
      </div>
    </footer>
  );
}

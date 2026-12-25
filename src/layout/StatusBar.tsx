import { AlertTriangle, Radio } from "lucide-react";
import { formatBytes, formatRate } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

const ENDINGS = ["无", "CRLF", "LF", "CR"] as const;
const FLOW_LABEL = { N: "无流控", H: "RTS/CTS", S: "XON/XOFF" } as const;
const VIEW_LABEL = { T: "UTF-8", H: "HEX", D: "DEC" } as const;

export function StatusBar() {
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const toast = useWorkbenchStore((s) => s.toast);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const connected = session.status === "connected";
  const opening = session.status === "opening";

  return (
    <footer className="h-[24px] shrink-0 bg-[#18181a] px-3 flex items-center justify-between text-[11px] text-[#868a91] select-none">
      {/* Left: Connection state & port summary */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-1.5 shrink-0">
          <span
            className={`w-2 h-2 rounded-full ${
              connected
                ? "bg-[#6aab73]"
                : opening
                  ? "bg-[#cf8e6d] animate-pulse"
                  : "bg-[#5a5d64]"
            }`}
          />
          <span className={connected ? "text-[#dfe1e5]" : "text-[#868a91]"}>
            {connected ? "已连接" : opening ? "连接中" : "未连接"}
          </span>
        </div>

        <span className="text-[#393b40]">|</span>

        <span className="font-mono-ide text-[11px] truncate">
          {session.port
            ? `${session.port} · ${session.baud} ${session.bits}${session.parity}${session.stop} · ${FLOW_LABEL[session.flow]}`
            : "等待硬件串口"}
        </span>

        {session.captureActive && (
          <span className="flex items-center gap-1 text-[#cf8e6d] shrink-0">
            <Radio className="w-3 h-3 animate-pulse" />
            <span>写盘中</span>
          </span>
        )}

        {(session.lost > 0 || session.expired > 0) && (
          <span className="flex items-center gap-1 text-[#cf8e6d] shrink-0">
            <AlertTriangle className="w-3 h-3" />
            <span>
              丢弃 {formatBytes(session.lost)} · 截断 {session.expired}
            </span>
          </span>
        )}

        {toast && (
          <span
            className={`truncate ${
              toast.tone === "error"
                ? "text-[#f75464]"
                : toast.tone === "success"
                  ? "text-[#6aab73]"
                  : "text-[#6b9bfa]"
            }`}
          >
            · {toast.text}
          </span>
        )}
      </div>

      {/* Right: Metrics & quick IDE status indicators */}
      <div className="flex items-center gap-3 shrink-0 font-mono-ide text-[11px]">
        <span className="text-[#6b9bfa]" title="已接收字节与实时速率">
          ↓ {formatBytes(session.rx)}
          {connected && session.rxRate > 0 ? ` (${formatRate(session.rxRate)})` : ""}
        </span>
        <span className="text-[#cf8e6d]" title="已发送字节与实时速率">
          ↑ {formatBytes(session.tx)}
          {connected && session.txRate > 0 ? ` (${formatRate(session.txRate)})` : ""}
        </span>

        <span className="text-[#393b40]">|</span>

        <button
          type="button"
          onClick={() =>
            updateSession(session.id, { follow: !session.follow }, true)
          }
          className={`px-1 rounded hover:bg-[#2b2d30] cursor-pointer ${
            session.follow ? "text-[#dfe1e5]" : "text-[#6f737a]"
          }`}
          title="切换自动滚动"
        >
          {session.follow ? "Follow" : "Manual"}
        </button>

        <span className="text-[#9da0a8]">{VIEW_LABEL[session.viewMode]}</span>
        <span className="text-[#9da0a8]">{ENDINGS[session.ending]}</span>
      </div>
    </footer>
  );
}

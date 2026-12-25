import {
  Download,
  FileCode2,
  FileUp,
  Minus,
  Radio,
  Square,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

export function TransferPanel() {
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const startFileSend = useWorkbenchStore((s) => s.startFileSend);
  const cancelFileSend = useWorkbenchStore((s) => s.cancelFileSend);
  const toggleCapture = useWorkbenchStore((s) => s.toggleCapture);
  const loadTextIntoComposer = useWorkbenchStore((s) => s.loadTextIntoComposer);
  const exportSessionLog = useWorkbenchStore((s) => s.exportSessionLog);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const connected = session.status === "connected";

  const pct =
    session.fileProgress && session.fileProgress.total > 0
      ? Math.min(
          100,
          Math.round((session.fileProgress.sent / session.fileProgress.total) * 100)
        )
      : 0;

  return (
    <div className="h-full flex flex-col bg-[#1e1f22] rounded-[8px] border border-[#2b2d30] overflow-hidden">
      <div className="h-[34px] shrink-0 px-3 flex items-center justify-between border-b border-[#2b2d30]">
        <span className="text-[12px] font-medium text-[#dfe1e5]">文件与抓包</span>
        <button
          type="button"
          onClick={() => toggleLeftPanel("transfer")}
          title="收起面板"
          className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
        >
          <Minus className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-3 space-y-4">
        {/* Raw File Streaming */}
        <section className="space-y-2">
          <div className="text-[11px] font-medium text-[#bcbec4]">流式发送文件</div>
          <p className="text-[11px] text-[#868a91] leading-relaxed">
            按 4096 字节分块直接写入串口，不附加编码转换、校验或行结束符。
          </p>

          {session.fileSending && session.fileProgress && (
            <div className="p-2 rounded-[6px] bg-[#18181a] border border-[#2b2d30] space-y-1.5">
              <div className="flex items-center justify-between text-[11px] font-mono-ide">
                <span className="text-[#6b9bfa]">{pct}%</span>
                <span className="text-[#868a91]">
                  {formatBytes(session.fileProgress.sent)} /{" "}
                  {formatBytes(session.fileProgress.total)}
                </span>
              </div>
              <div className="h-1.5 rounded-full bg-[#2b2d30] overflow-hidden">
                <div
                  className="h-full bg-[#3574f0] transition-all"
                  style={{ width: `${pct}%` }}
                />
              </div>
            </div>
          )}

          <div className="flex gap-1.5">
            {session.fileSending ? (
              <button
                type="button"
                onClick={() => void cancelFileSend(session.id)}
                className="flex-1 h-[28px] rounded-[5px] bg-[#3c2427] border border-[#5c3036] text-[#f75464] text-[11px] flex items-center justify-center gap-1.5 hover:bg-[#4e2a2f] cursor-pointer"
              >
                <Square className="w-3 h-3 fill-current" />
                <span>停止文件发送</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={!connected}
                onClick={() => void startFileSend(session.id)}
                className="flex-1 h-[28px] rounded-[5px] bg-[#25262b] border border-[#393b40] text-[#dfe1e5] text-[11px] flex items-center justify-center gap-1.5 hover:bg-[#2c2e34] disabled:opacity-45 disabled:cursor-not-allowed cursor-pointer"
              >
                <FileUp className="w-3.5 h-3.5" />
                <span>选择文件发送...</span>
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => void loadTextIntoComposer(session.id)}
            className="w-full h-[27px] rounded-[5px] bg-[#18181a] border border-[#2b2d30] text-[#bcbec4] text-[11px] flex items-center justify-center gap-1.5 hover:bg-[#25262b] hover:text-white cursor-pointer"
          >
            <FileCode2 className="w-3.5 h-3.5" />
            <span>载入 UTF-8 文本到发送框</span>
          </button>
        </section>

        {/* Continuous Disk Capture */}
        <section className="space-y-2 pt-3 border-t border-[#2b2d30]">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-medium text-[#bcbec4]">
              RX 持续写盘抓包
            </span>
            {session.captureActive && (
              <span className="text-[10px] text-[#cf8e6d] font-mono-ide">
                RECORDING
              </span>
            )}
          </div>
          <p className="text-[11px] text-[#868a91] leading-relaxed">
            后台串口线程将接收原始字节直接写入 `.bin` 文件，不受内存 4096 条上限限制。
          </p>

          {session.captureActive && session.capturePath && (
            <div className="px-2 py-1.5 rounded-[5px] bg-[#18181a] border border-[#3d3124] text-[10px] font-mono-ide text-[#cf8e6d] break-all">
              {session.capturePath}
            </div>
          )}

          <button
            type="button"
            disabled={!connected}
            onClick={() => void toggleCapture(session.id)}
            className={`w-full h-[28px] rounded-[5px] text-[11px] flex items-center justify-center gap-1.5 border transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
              session.captureActive
                ? "bg-[#3b2d1f] border-[#664b2f] text-[#cf8e6d] hover:bg-[#4b3926]"
                : "bg-[#25262b] border-[#393b40] text-[#dfe1e5] hover:bg-[#2c2e34]"
            }`}
          >
            <Radio
              className={`w-3.5 h-3.5 ${session.captureActive ? "animate-pulse" : ""}`}
            />
            <span>{session.captureActive ? "停止记录并 Flush" : "选择目标并开始记录..."}</span>
          </button>
        </section>

        {/* Memory Log Export */}
        <section className="space-y-1.5 pt-3 border-t border-[#2b2d30]">
          <div className="text-[11px] font-medium text-[#bcbec4] mb-1">
            导出当前会话内存日志
          </div>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "all")}
            className="w-full h-[27px] px-2.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30] text-[#bcbec4] text-[11px] flex items-center gap-2 hover:bg-[#25262b] hover:text-white cursor-pointer"
          >
            <Download className="w-3.5 h-3.5 text-[#868a91]" />
            <span>保存完整 TX/RX 记录 (.txt)</span>
          </button>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "rx-text")}
            className="w-full h-[27px] px-2.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30] text-[#bcbec4] text-[11px] flex items-center gap-2 hover:bg-[#25262b] hover:text-white cursor-pointer"
          >
            <Download className="w-3.5 h-3.5 text-[#868a91]" />
            <span>仅保存 RX 文本 (.txt)</span>
          </button>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "rx-raw")}
            className="w-full h-[27px] px-2.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30] text-[#bcbec4] text-[11px] flex items-center gap-2 hover:bg-[#25262b] hover:text-white cursor-pointer"
          >
            <Download className="w-3.5 h-3.5 text-[#868a91]" />
            <span>仅保存 RX 原始字节 (.bin)</span>
          </button>
        </section>
      </div>
    </div>
  );
}

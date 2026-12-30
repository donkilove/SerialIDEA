import {
  Download,
  FileCode2,
  FileUp,
  Minus,
  Radio,
  Square,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";

export function TransferPanel() {
  const session = useActiveSession((s) => ({
    id: s.id,
    status: s.status,
    fileSending: s.fileSending,
    fileProgress: s.fileProgress,
    captureActive: s.captureActive,
    capturePath: s.capturePath,
  }));
  const startFileSend = useWorkbenchStore((s) => s.startFileSend);
  const cancelFileSend = useWorkbenchStore((s) => s.cancelFileSend);
  const toggleCapture = useWorkbenchStore((s) => s.toggleCapture);
  const loadTextIntoComposer = useWorkbenchStore((s) => s.loadTextIntoComposer);
  const exportSessionLog = useWorkbenchStore((s) => s.exportSessionLog);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const connected = session.status === "connected";

  const pct =
    session.fileProgress && session.fileProgress.total > 0
      ? Math.min(
          100,
          Math.round((session.fileProgress.sent / session.fileProgress.total) * 100)
        )
      : 0;

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <span className="text-[13px] font-semibold text-[#f0f2f6]">文件与抓包</span>
        <button
          type="button"
          onClick={() => toggleLeftPanel("transfer")}
          title="收起面板"
          className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
        >
          <Minus className="w-4 h-4" />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-3.5 space-y-5">
        {/* Raw File Streaming */}
        <section className="space-y-2.5">
          <div className="text-[13px] font-medium text-[#f0f2f6]">流式发送文件</div>
          <p className="text-[12px] text-[#aeb4c0] leading-relaxed">
            按 4096 字节分块直接写入串口，不附加编码转换、校验或行结束符。
          </p>

          {session.fileSending && session.fileProgress && (
            <div className="p-2.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46] space-y-2">
              <div className="flex items-center justify-between text-[12px] font-mono-ide">
                <span className="text-[#7cc0ff] font-medium">{pct}%</span>
                <span className="text-[#c5cad4]">
                  {formatBytes(session.fileProgress.sent)} /{" "}
                  {formatBytes(session.fileProgress.total)}
                </span>
              </div>
              <div className="h-2 rounded-full bg-[#313540] overflow-hidden">
                <div
                  className="h-full bg-[#4582f7] transition-all"
                  style={{ width: `${pct}%` }}
                />
              </div>
            </div>
          )}

          <div className="flex gap-2">
            {session.fileSending ? (
              <button
                type="button"
                onClick={() => void cancelFileSend(session.id)}
                className="flex-1 h-[32px] rounded-[6px] bg-[#4a262c] border border-[#783d46] text-[#ff8a95] text-[12.5px] font-medium flex items-center justify-center gap-1.5 hover:bg-[#5c2f36] cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                <span>停止文件发送</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={!connected}
                onClick={() => void startFileSend(session.id)}
                className="flex-1 h-[32px] rounded-[6px] bg-[#2f333d] border border-[#4b505d] text-[#f0f2f6] text-[12.5px] font-medium flex items-center justify-center gap-1.5 hover:bg-[#393e4b] disabled:opacity-45 disabled:cursor-not-allowed cursor-pointer"
              >
                <FileUp className="w-4 h-4" />
                <span>选择文件发送...</span>
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => void loadTextIntoComposer(session.id)}
            className="w-full h-[31px] rounded-[6px] bg-[#1e2026] border border-[#383c46] text-[#d4d8e1] text-[12.5px] flex items-center justify-center gap-1.5 hover:bg-[#2f333d] hover:text-white cursor-pointer"
          >
            <FileCode2 className="w-4 h-4" />
            <span>载入 UTF-8 文本到发送框</span>
          </button>
        </section>

        {/* Continuous Disk Capture */}
        <section className="space-y-2.5 pt-4 border-t border-[#383c46]">
          <div className="flex items-center justify-between">
            <span className="text-[13px] font-medium text-[#f0f2f6]">
              RX 持续写盘抓包
            </span>
            {session.captureActive && (
              <span className="text-[11px] text-[#f5b971] font-mono-ide font-medium">
                RECORDING
              </span>
            )}
          </div>
          <p className="text-[12px] text-[#aeb4c0] leading-relaxed">
            后台串口线程将接收原始字节直接写入 `.bin` 文件，不受内存 4096 帧上限限制。
          </p>

          {session.captureActive && session.capturePath && (
            <div className="px-2.5 py-2 rounded-[6px] bg-[#1b1d22] border border-[#614a2f] text-[11.5px] font-mono-ide text-[#f5b971] break-all">
              {session.capturePath}
            </div>
          )}

          <button
            type="button"
            disabled={!connected}
            onClick={() => void toggleCapture(session.id)}
            className={`w-full h-[32px] rounded-[6px] text-[12.5px] font-medium flex items-center justify-center gap-1.5 border transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
              session.captureActive
                ? "bg-[#463421] border-[#7a5a36] text-[#f5b971] hover:bg-[#574029]"
                : "bg-[#2f333d] border-[#4b505d] text-[#f0f2f6] hover:bg-[#393e4b]"
            }`}
          >
            <Radio
              className={`w-4 h-4 ${session.captureActive ? "animate-pulse" : ""}`}
            />
            <span>{session.captureActive ? "停止记录并 Flush" : "选择目标并开始记录..."}</span>
          </button>
        </section>

        {/* Memory Log Export */}
        <section className="space-y-2 pt-4 border-t border-[#383c46]">
          <div className="text-[13px] font-medium text-[#f0f2f6] mb-1">
            导出当前会话内存日志
          </div>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "all")}
            className="w-full h-[31px] px-3 rounded-[6px] bg-[#1e2026] border border-[#383c46] text-[#d4d8e1] text-[12.5px] flex items-center gap-2 hover:bg-[#2f333d] hover:text-white cursor-pointer"
          >
            <Download className="w-4 h-4 text-[#aeb4c0]" />
            <span>保存完整 TX/RX 记录 (.txt)</span>
          </button>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "rx-text")}
            className="w-full h-[31px] px-3 rounded-[6px] bg-[#1e2026] border border-[#383c46] text-[#d4d8e1] text-[12.5px] flex items-center gap-2 hover:bg-[#2f333d] hover:text-white cursor-pointer"
          >
            <Download className="w-4 h-4 text-[#aeb4c0]" />
            <span>仅保存 RX 文本 (.txt)</span>
          </button>
          <button
            type="button"
            onClick={() => void exportSessionLog(session.id, "rx-raw")}
            className="w-full h-[31px] px-3 rounded-[6px] bg-[#1e2026] border border-[#383c46] text-[#d4d8e1] text-[12.5px] flex items-center gap-2 hover:bg-[#2f333d] hover:text-white cursor-pointer"
          >
            <Download className="w-4 h-4 text-[#aeb4c0]" />
            <span>仅保存 RX 原始字节 (.bin)</span>
          </button>
        </section>
      </div>
    </div>
  );
}

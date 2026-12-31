import { useEffect, useState } from "react";
import {
  Braces,
  FileCode2,
  FileUp,
  Repeat,
  SendHorizontal,
  Square,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import { previewPayload } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
import type { ChecksumMode, DataMode } from "../types/serial";

const ENDINGS = [
  { value: 0, label: "无" },
  { value: 1, label: "CRLF" },
  { value: 2, label: "LF" },
  { value: 3, label: "CR" },
];

const CHECKSUMS: { value: ChecksumMode; label: string }[] = [
  { value: "N", label: "无校验" },
  { value: "X", label: "XOR-8" },
  { value: "S", label: "SUM-8" },
  { value: "L", label: "LRC" },
  { value: "8", label: "CRC-8/MAXIM" },
  { value: "C", label: "CRC-16/MODBUS (LE)" },
  { value: "M", label: "CRC-16/MODBUS (BE)" },
  { value: "K", label: "CRC-16/CCITT (BE)" },
  { value: "k", label: "CRC-16/CCITT (LE)" },
  { value: "3", label: "CRC-32 (LE)" },
  { value: "4", label: "CRC-32 (BE)" },
];

export function ComposerPanel({ height }: { height: number }) {
  const session = useActiveSession((s) => ({
    id: s.id,
    status: s.status,
    input: s.input,
    sendMode: s.sendMode,
    checksum: s.checksum,
    ending: s.ending,
    frameHeader: s.frameHeader,
    frameFooter: s.frameFooter,
    escapeText: s.escapeText,
    fileSending: s.fileSending,
    fileProgress: s.fileProgress,
    autoSend: s.autoSend,
    intervalInput: s.intervalInput,
    sendHistory: s.sendHistory,
  }));
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const send = useWorkbenchStore((s) => s.send);
  const navigateHistory = useWorkbenchStore((s) => s.navigateHistory);
  const toggleAutoSend = useWorkbenchStore((s) => s.toggleAutoSend);
  const loadTextIntoComposer = useWorkbenchStore((s) => s.loadTextIntoComposer);
  const startFileSend = useWorkbenchStore((s) => s.startFileSend);
  const cancelFileSend = useWorkbenchStore((s) => s.cancelFileSend);

  const connected = session.status === "connected";

  const [wrapOpen, setWrapOpen] = useState(false);
  const hasWrap =
    session.frameHeader.trim().length > 0 ||
    session.frameFooter.trim().length > 0 ||
    session.escapeText;

  const [wirePreview, setWirePreview] = useState<{
    len: number;
    tailHex: string;
    error: string | null;
  } | null>(null);

  useEffect(() => {
    if (!session.input) {
      setWirePreview(null);
      return;
    }
    let cancelled = false;
    const handle = window.setTimeout(() => {
      void previewPayload(
        session.input,
        session.sendMode,
        session.checksum,
        session.ending,
        {
          headerHex: session.frameHeader,
          footerHex: session.frameFooter,
          escapeText: session.escapeText,
        }
      )
        .then((bytes) => {
          if (cancelled) return;
          const tail = bytes
            .slice(-6)
            .map((b) => b.toString(16).toUpperCase().padStart(2, "0"))
            .join(" ");
          setWirePreview({ len: bytes.length, tailHex: tail, error: null });
        })
        .catch((err) => {
          if (cancelled) return;
          setWirePreview({ len: 0, tailHex: "", error: String(err) });
        });
    }, 80);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
  }, [
    session.input,
    session.sendMode,
    session.checksum,
    session.ending,
    session.frameHeader,
    session.frameFooter,
    session.escapeText,
  ]);

  return (
    <div
      style={{ height }}
      className="shrink-0 flex flex-col bg-[#24262c] border-t border-[#383c46]"
    >
      {/* Control Ribbon */}
      <div className="min-h-[38px] shrink-0 px-3 py-1 flex flex-wrap items-center justify-between gap-2 border-b border-[#383c46] select-none">
        <div className="flex flex-wrap items-center gap-2">
          {/* Send mode */}
          <div className="flex items-center p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
            {(
              [
                ["文本", "T"],
                ["HEX", "H"],
                ["DEC", "D"],
              ] as [string, DataMode][]
            ).map(([label, mode]) => (
              <button
                key={mode}
                type="button"
                onClick={() =>
                  updateSession(
                    session.id,
                    {
                      sendMode: mode,
                      ending: mode === "T" ? 1 : 0,
                      error: null,
                    },
                    true
                  )
                }
                className={`h-[24px] px-2.5 rounded-[4px] text-[12px] font-medium transition-colors cursor-pointer ${
                  session.sendMode === mode
                    ? "bg-[#35568f] text-white"
                    : "text-[#aeb4c0] hover:text-white"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {/* Ending selector */}
          <select
            aria-label="行结束符"
            value={session.ending}
            onChange={(e) =>
              updateSession(session.id, { ending: Number(e.target.value) }, true)
            }
            className="h-[28px] px-2 rounded-[6px] bg-[#1b1d22] border border-[#464b58] text-[12px] font-mono-ide text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none cursor-pointer"
          >
            {ENDINGS.map((end) => (
              <option key={end.value} value={end.value} className="bg-[#2a2d34]">
                结束符: {end.label}
              </option>
            ))}
          </select>

          {/* Checksum selector */}
          <select
            aria-label="自动校验"
            value={session.checksum}
            onChange={(e) =>
              updateSession(
                session.id,
                { checksum: e.target.value as ChecksumMode },
                true
              )
            }
            className="h-[28px] px-2 rounded-[6px] bg-[#1b1d22] border border-[#464b58] text-[12px] text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none cursor-pointer"
          >
            {CHECKSUMS.map((c) => (
              <option key={c.value} value={c.value} className="bg-[#2a2d34]">
                {c.label}
              </option>
            ))}
          </select>

          <button
            type="button"
            onClick={() => setWrapOpen((v) => !v)}
            title="配置可选帧头/帧尾 HEX 封装与文本转义 (\\r\\n\\xHH)"
            className={`h-[28px] px-2 rounded-[6px] flex items-center gap-1 text-[12px] border transition-colors cursor-pointer ${
              hasWrap || wrapOpen
                ? "bg-[#313644] border-[#5590ff] text-white"
                : "bg-[#1b1d22] border-[#464b58] text-[#c5cad4] hover:text-white"
            }`}
          >
            <Braces className="w-3.5 h-3.5" />
            <span>封装{hasWrap ? " · 已启" : ""}</span>
          </button>

          <div className="h-[16px] w-[1px] bg-[#383c46]" />

          {/* Auto-send controls */}
          <div className="flex items-center gap-1.5">
            <input
              type="text"
              value={session.intervalInput}
              disabled={session.autoSend}
              onChange={(e) =>
                updateSession(session.id, { intervalInput: e.target.value })
              }
              title="定时发送周期 (1–3600000 ms)"
              className="w-[66px] h-[28px] px-2 rounded-[6px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[12.5px] text-[#f0f2f6] text-right focus:border-[#5590ff] focus:outline-none disabled:opacity-55"
            />
            <span className="text-[11.5px] text-[#aeb4c0] font-mono-ide">ms</span>
            <button
              type="button"
              onClick={() => void toggleAutoSend(session.id)}
              disabled={!connected && !session.autoSend}
              className={`h-[28px] px-2.5 rounded-[6px] flex items-center gap-1.5 text-[12px] font-medium border transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
                session.autoSend
                  ? "bg-[#1f3d2b] border-[#34694a] text-[#66e098]"
                  : "bg-[#2c2f37] border-[#464b58] text-[#e2e5ec] hover:bg-[#353944] hover:text-white"
              }`}
            >
              <Repeat
                className={`w-3.5 h-3.5 ${session.autoSend ? "animate-spin" : ""}`}
                style={session.autoSend ? { animationDuration: "2.5s" } : undefined}
              />
              <span>{session.autoSend ? "停止定时" : "定时"}</span>
            </button>
          </div>
        </div>

        {/* Right: Quick file utilities */}
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => void loadTextIntoComposer(session.id)}
            title="载入 UTF-8 文本文件到输入框"
            className="h-[28px] px-2.5 rounded-[5px] flex items-center gap-1.5 text-[12px] text-[#c5cad4] hover:bg-[#313540] hover:text-white cursor-pointer"
          >
            <FileCode2 className="w-3.5 h-3.5" />
            <span>载入文本</span>
          </button>
          {session.fileSending ? (
            <button
              type="button"
              onClick={() => void cancelFileSend(session.id)}
              className="h-[28px] px-2.5 rounded-[5px] flex items-center gap-1.5 text-[12px] bg-[#4a262c] border border-[#783d46] text-[#ff8a95] hover:bg-[#5c2f36] cursor-pointer"
            >
              <Square className="w-3 h-3 fill-current" />
              <span>
                停止{" "}
                {session.fileProgress
                  ? `(${formatBytes(session.fileProgress.sent)}/${formatBytes(session.fileProgress.total)})`
                  : ""}
              </span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!connected}
              onClick={() => void startFileSend(session.id)}
              title="按 4096 字节分块直接发送任意文件"
              className="h-[28px] px-2.5 rounded-[5px] flex items-center gap-1.5 text-[12px] text-[#c5cad4] hover:bg-[#313540] hover:text-white disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
            >
              <FileUp className="w-3.5 h-3.5" />
              <span>发文件</span>
            </button>
          )}
        </div>
      </div>

      {/* Optional Frame Header/Footer & Escape Strip */}
      {wrapOpen && (
        <div className="shrink-0 px-3 py-1.5 flex flex-wrap items-center gap-3 bg-[#202228] border-b border-[#383c46] text-[12px] select-none">
          <div className="flex items-center gap-1.5">
            <span className="text-[#aeb4c0]">帧头 HEX</span>
            <input
              type="text"
              value={session.frameHeader}
              onChange={(e) =>
                updateSession(session.id, { frameHeader: e.target.value }, false)
              }
              onBlur={() => updateSession(session.id, {}, true)}
              placeholder="如 AA 55"
              className="w-[104px] h-[25px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[12px] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
            />
          </div>
          <div className="flex items-center gap-1.5">
            <span className="text-[#aeb4c0]">帧尾 HEX</span>
            <input
              type="text"
              value={session.frameFooter}
              onChange={(e) =>
                updateSession(session.id, { frameFooter: e.target.value }, false)
              }
              onBlur={() => updateSession(session.id, {}, true)}
              placeholder="如 EE FF"
              className="w-[104px] h-[25px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[12px] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
            />
          </div>
          <label className="flex items-center gap-1.5 text-[#c5cad4] cursor-pointer">
            <input
              type="checkbox"
              checked={session.escapeText}
              onChange={(e) =>
                updateSession(session.id, { escapeText: e.target.checked }, true)
              }
              className="accent-[#4582f7] cursor-pointer"
            />
            <span>文本转义 (\r \n \t \xHH)</span>
          </label>
          <span className="ml-auto text-[11px] text-[#8e95a3]">
            结构: 帧头 + 负载 + 校验(负载) + 帧尾 + 结束符
          </span>
        </div>
      )}

      {/* Input Area + Send Button */}
      <div className="flex-1 min-h-0 p-3 flex gap-3">
        <div className="flex-1 min-w-0 flex flex-col">
          <textarea
            value={session.input}
            onChange={(e) =>
              updateSession(session.id, {
                input: e.target.value,
                historyIndex: -1,
                error: null,
              })
            }
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void send(session.id);
                return;
              }
              if (e.key === "ArrowUp" && !e.shiftKey && !e.ctrlKey && !e.altKey) {
                const el = e.currentTarget;
                const beforeCursor = el.value.slice(0, el.selectionStart);
                if (!beforeCursor.includes("\n")) {
                  e.preventDefault();
                  navigateHistory(session.id, "prev");
                }
              } else if (
                e.key === "ArrowDown" &&
                !e.shiftKey &&
                !e.ctrlKey &&
                !e.altKey
              ) {
                const el = e.currentTarget;
                const afterCursor = el.value.slice(el.selectionEnd);
                if (!afterCursor.includes("\n")) {
                  e.preventDefault();
                  navigateHistory(session.id, "next");
                }
              }
            }}
            placeholder={
              session.sendMode === "H"
                ? "输入成对十六进制字节，例如 01 03 00 00 00 0A（Enter 发送，Shift+Enter 换行）"
                : session.sendMode === "D"
                  ? "输入十进制字节（0–255，空格或逗号分隔），例如 1, 3, 0, 10"
                  : "输入 UTF-8 文本并按 Enter 发送（Shift+Enter 换行）"
            }
            spellCheck={false}
            className="flex-1 w-full resize-none rounded-[6px] px-3 py-2 bg-[#1b1d22] border border-[#464b58] focus:border-[#5590ff] focus:outline-none font-mono-ide text-[14px] text-[#f2f4f8] placeholder:text-[#7f8694] select-text"
          />

          {/* Micro footer showing wire preview / validation */}
          <div className="mt-1.5 flex items-center justify-between text-[11.5px] min-h-[18px]">
            {wirePreview?.error ? (
              <span className="text-[#ff9aa4] truncate">{wirePreview.error}</span>
            ) : wirePreview ? (
              <span className="text-[#b4bac6] font-mono-ide truncate">
                实际帧长 {wirePreview.len} B
                {session.checksum !== "N" || session.ending !== 0
                  ? ` · 尾部 HEX: ${wirePreview.tailHex}`
                  : ""}
              </span>
            ) : (
              <span className="text-[#9aa1ae]">
                校验位于负载与行结束符之间 · CRC-16 低字节在前
              </span>
            )}
            <span className="text-[#9aa1ae] shrink-0">
              {session.sendHistory.length > 0
                ? `↑↓ 历史 (${session.sendHistory.length}) · `
                : "↑↓ 历史 · "}
              Enter 发送 · Shift+Enter 换行
            </span>
          </div>
        </div>

        <button
          type="button"
          disabled={!connected || session.fileSending}
          onClick={() => void send(session.id)}
          className="w-[88px] self-stretch mb-[24px] rounded-[6px] bg-[#4582f7] hover:bg-[#5991ff] disabled:bg-[#2c2f37] disabled:text-[#7f8694] text-white font-medium text-[13px] flex flex-col items-center justify-center gap-1.5 transition-colors cursor-pointer disabled:cursor-not-allowed shrink-0"
        >
          <SendHorizontal className="w-4 h-4" />
          <span>发送</span>
        </button>
      </div>
    </div>
  );
}

import { useState } from "react";
import { Bot, Minus, Plus, RotateCcw, Trash2 } from "lucide-react";
import { validateMatchPattern } from "../lib/autoReply";
import { previewPayload } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
import type { ChecksumMode, DataMode, MatchMode } from "../types/serial";

const MATCH_LABEL: Record<MatchMode, string> = {
  text: "文本",
  hex: "HEX",
  regex: "正则",
};
const MODE_LABEL: Record<DataMode, string> = {
  T: "UTF-8",
  H: "HEX",
  D: "DEC",
};
const ENDING_LABEL = ["无", "CRLF", "LF", "CR"] as const;
const CHECKSUM_LABEL: Record<ChecksumMode, string> = {
  N: "",
  X: "+XOR8",
  S: "+SUM8",
  L: "+LRC",
  "8": "+CRC8",
  C: "+CRC16",
  M: "+CRC16BE",
  K: "+CCITT",
  k: "+CCITTLE",
  "3": "+CRC32",
  "4": "+CRC32BE",
};

export function AutoReplyPanel() {
  const session = useActiveSession((s) => ({
    id: s.id,
    autoReplyEnabled: s.autoReplyEnabled,
    autoReplyHits: s.autoReplyHits,
  }));
  const rules = useWorkbenchStore((s) => s.autoReplyRules);
  const setSessionAutoReply = useWorkbenchStore((s) => s.setSessionAutoReply);
  const addAutoReplyRule = useWorkbenchStore((s) => s.addAutoReplyRule);
  const toggleAutoReplyRule = useWorkbenchStore((s) => s.toggleAutoReplyRule);
  const deleteAutoReplyRule = useWorkbenchStore((s) => s.deleteAutoReplyRule);
  const resetAutoReplyHits = useWorkbenchStore((s) => s.resetAutoReplyHits);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const [matchMode, setMatchMode] = useState<MatchMode>("text");
  const [matchPattern, setMatchPattern] = useState("");
  const [replyMode, setReplyMode] = useState<DataMode>("T");
  const [replyPayload, setReplyPayload] = useState("");
  const [replyChecksum, setReplyChecksum] = useState<ChecksumMode>("N");
  const [replyEnding, setReplyEnding] = useState<number>(1);
  const [delayMs, setDelayMs] = useState<string>("10");
  const [formError, setFormError] = useState<string | null>(null);

  const handleSave = async () => {
    const trimmedPattern = matchPattern.trim();
    const err = validateMatchPattern(matchMode, trimmedPattern);
    if (err) {
      setFormError(err);
      return;
    }
    const trimmedReply = replyPayload.trim();
    if (!trimmedReply) {
      setFormError("请输入自动回复内容");
      return;
    }
    try {
      await previewPayload(trimmedReply, replyMode, replyChecksum, replyEnding);
    } catch (encodeErr) {
      setFormError(`回复内容无效：${String(encodeErr)}`);
      return;
    }
    const parsedDelay = Math.max(0, Math.min(10000, Number.parseInt(delayMs, 10) || 0));
    const saved = await addAutoReplyRule({
      name: name.trim() || `${MATCH_LABEL[matchMode]}: ${trimmedPattern.slice(0, 14)}`,
      enabled: true,
      matchMode,
      matchPattern: trimmedPattern,
      replyPayload: trimmedReply,
      replyMode,
      replyChecksum,
      replyEnding,
      delayMs: parsedDelay,
    });
    if (saved) {
      setName("");
      setMatchPattern("");
      setReplyPayload("");
      setFormError(null);
      setAdding(false);
    }
  };

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      {/* Header */}
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <div className="flex items-center gap-2 text-[13px] font-semibold text-[#f0f2f6]">
          <span>自动应答</span>
          {session.autoReplyEnabled && (
            <span className="px-1.5 py-0.5 rounded text-[10.5px] font-normal bg-[#1f3d2b] text-[#66e098] border border-[#34694a]">
              运行中
            </span>
          )}
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setAdding((v) => !v)}
            title="新建自动应答规则"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Plus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("autoreply")}
            title="收起面板"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Minus className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Master Enable Bar */}
      <div className="px-3 py-2.5 bg-[#202228] border-b border-[#383c46] flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="text-[12.5px] font-medium text-[#f0f2f6]">
            本会话启用自动应答
          </div>
          <div className="text-[11px] text-[#9aa1ae]">
            匹配 RX 帧后按延时自动发送回复
          </div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={session.autoReplyEnabled}
          onClick={() =>
            setSessionAutoReply(session.id, !session.autoReplyEnabled)
          }
          className={`w-[38px] h-[20px] rounded-full p-0.5 transition-colors cursor-pointer shrink-0 ${
            session.autoReplyEnabled ? "bg-[#5cd68d]" : "bg-[#434856]"
          }`}
        >
          <span
            className={`block w-[16px] h-[16px] rounded-full bg-white transition-transform ${
              session.autoReplyEnabled ? "translate-x-[18px]" : "translate-x-0"
            }`}
          />
        </button>
      </div>

      {/* Add Rule Form */}
      {adding && (
        <div className="p-3 bg-[#1e2026] border-b border-[#383c46] space-y-2 text-[12px]">
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="规则名称（可选）"
            className="w-full h-[28px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
          />

          <div className="flex gap-1.5">
            <select
              value={matchMode}
              onChange={(e) => setMatchMode(e.target.value as MatchMode)}
              className="w-[74px] h-[28px] px-1.5 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[#e2e5ec] cursor-pointer"
            >
              <option value="text">文本</option>
              <option value="hex">HEX</option>
              <option value="regex">正则</option>
            </select>
            <input
              type="text"
              value={matchPattern}
              onChange={(e) => {
                setMatchPattern(e.target.value);
                setFormError(null);
              }}
              placeholder="收到匹配，如 AT 或 01 03"
              className="flex-1 min-w-0 h-[28px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
            />
          </div>

          <div className="flex gap-1.5">
            <select
              value={replyMode}
              onChange={(e) => {
                const m = e.target.value as DataMode;
                setReplyMode(m);
                setReplyEnding(m === "T" ? 1 : 0);
              }}
              className="w-[74px] h-[28px] px-1.5 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[#e2e5ec] cursor-pointer"
            >
              <option value="T">UTF-8</option>
              <option value="H">HEX</option>
              <option value="D">DEC</option>
            </select>
            <input
              type="text"
              value={replyPayload}
              onChange={(e) => {
                setReplyPayload(e.target.value);
                setFormError(null);
              }}
              placeholder="回复内容，如 OK 或 01 03 02 00 64"
              className="flex-1 min-w-0 h-[28px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
            />
          </div>

          <div className="grid grid-cols-3 gap-1.5">
            <select
              value={replyChecksum}
              onChange={(e) => setReplyChecksum(e.target.value as ChecksumMode)}
              className="h-[26px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[11.5px] text-[#e2e5ec] cursor-pointer"
            >
              <option value="N">无校验</option>
              <option value="X">XOR-8</option>
              <option value="S">SUM-8</option>
              <option value="C">CRC-16</option>
            </select>
            <select
              value={replyEnding}
              onChange={(e) => setReplyEnding(Number(e.target.value))}
              className="h-[26px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[11.5px] text-[#e2e5ec] cursor-pointer"
            >
              {ENDING_LABEL.map((lbl, idx) => (
                <option key={lbl} value={idx}>
                  尾: {lbl}
                </option>
              ))}
            </select>
            <div className="flex items-center gap-1">
              <input
                type="text"
                value={delayMs}
                onChange={(e) => setDelayMs(e.target.value)}
                title="回复延时 (ms)"
                className="w-full h-[26px] px-1.5 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[11.5px] text-right text-[#f0f2f6]"
              />
              <span className="text-[11px] text-[#9aa1ae]">ms</span>
            </div>
          </div>

          {formError && <div className="text-[11.5px] text-[#ff9aa4]">{formError}</div>}

          <div className="flex justify-end gap-1.5">
            <button
              type="button"
              onClick={() => {
                setAdding(false);
                setFormError(null);
              }}
              className="px-2.5 h-[26px] rounded-[5px] bg-[#2c2f37] text-[#c5cad4] hover:text-white cursor-pointer"
            >
              取消
            </button>
            <button
              type="button"
              onClick={() => void handleSave()}
              className="px-3 h-[26px] rounded-[5px] bg-[#4582f7] hover:bg-[#5991ff] text-white font-medium cursor-pointer"
            >
              保存规则
            </button>
          </div>
        </div>
      )}

      {/* Rules List */}
      <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
        {rules.length === 0 ? (
          <div className="py-10 text-center text-[12px] text-[#9aa1ae] space-y-2">
            <Bot className="w-6 h-6 mx-auto text-[#7f8694]" />
            <div>点击右上角「+」添加自动应答规则</div>
          </div>
        ) : (
          rules.map((rule) => {
            const hits = session.autoReplyHits[rule.id] ?? 0;
            return (
              <div
                key={rule.id}
                className={`p-2.5 rounded-[6px] border space-y-1.5 transition-colors ${
                  rule.enabled
                    ? "bg-[#1e2026] border-[#3d424e]"
                    : "bg-[#1b1d22] border-[#31343d] opacity-65"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <label className="flex items-center gap-2 min-w-0 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={rule.enabled}
                      onChange={() => void toggleAutoReplyRule(rule.id)}
                      className="accent-[#4582f7] cursor-pointer"
                    />
                    <span className="text-[12.5px] font-medium text-[#f0f2f6] truncate">
                      {rule.name}
                    </span>
                  </label>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {hits > 0 && (
                      <span className="px-1.5 py-0.5 rounded bg-[#1f3d2b] text-[#66e098] font-mono-ide text-[10.5px]">
                        ×{hits}
                      </span>
                    )}
                    <button
                      type="button"
                      onClick={() => void deleteAutoReplyRule(rule.id)}
                      title="删除规则"
                      className="p-0.5 rounded text-[#9aa1ae] hover:text-[#ff8a95] hover:bg-[#4a262c] cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                <div className="font-mono-ide text-[11.5px] space-y-0.5 pl-5">
                  <div className="text-[#aeb4c0] truncate">
                    <span className="text-[#7cc0ff]">RX [{MATCH_LABEL[rule.matchMode]}]</span>{" "}
                    {rule.matchPattern}
                  </div>
                  <div className="text-[#d4d8e1] truncate">
                    <span className="text-[#f5b971]">
                      TX [{MODE_LABEL[rule.replyMode]}
                      {CHECKSUM_LABEL[rule.replyChecksum]}]
                    </span>{" "}
                    {rule.replyPayload}
                    <span className="text-[#9aa1ae] ml-1.5">
                      ({rule.delayMs}ms · {ENDING_LABEL[rule.replyEnding]})
                    </span>
                  </div>
                </div>
              </div>
            );
          })
        )}
      </div>

      {/* Footer hit reset */}
      <div className="shrink-0 px-3 py-2 border-t border-[#383c46] bg-[#202228] flex items-center justify-between text-[11.5px] text-[#9aa1ae]">
        <span>共 {rules.length} 条规则</span>
        <button
          type="button"
          onClick={() => resetAutoReplyHits(session.id)}
          className="flex items-center gap-1 px-1.5 py-0.5 rounded hover:bg-[#313540] hover:text-white cursor-pointer"
        >
          <RotateCcw className="w-3 h-3" />
          <span>清零命中计数</span>
        </button>
      </div>
    </div>
  );
}

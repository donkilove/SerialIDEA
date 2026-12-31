import { useEffect, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Circle,
  Loader2,
  Minus,
  Play,
  Plus,
  Square,
  Trash2,
  XCircle,
} from "lucide-react";
import { validateMatchPattern } from "../lib/autoReply";
import { previewPayload } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
import type {
  ChecksumMode,
  CommandSequence,
  DataMode,
  MatchMode,
  SequenceStep,
} from "../types/serial";

const MODE_TAG: Record<DataMode, string> = { T: "UTF-8", H: "HEX", D: "DEC" };
const ENDING_LABEL = ["无", "CRLF", "LF", "CR"] as const;

export function SequencePanel() {
  const session = useActiveSession((s) => ({
    id: s.id,
    status: s.status,
    sequenceRunning: s.sequenceRunning,
    sequenceState: s.sequenceState,
  }));
  const sequences = useWorkbenchStore((s) => s.sequences);
  const saveSequencesList = useWorkbenchStore((s) => s.saveSequencesList);
  const runSequence = useWorkbenchStore((s) => s.runSequence);
  const stopSequence = useWorkbenchStore((s) => s.stopSequence);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const connected = session.status === "connected";

  const [selectedSeqId, setSelectedSeqId] = useState<string>("");
  const [addingStep, setAddingStep] = useState(false);
  const [stepName, setStepName] = useState("");
  const [stepMode, setStepMode] = useState<DataMode>("T");
  const [stepPayload, setStepPayload] = useState("");
  const [stepChecksum, setStepChecksum] = useState<ChecksumMode>("N");
  const [stepEnding, setStepEnding] = useState<number>(1);
  const [stepDelay, setStepDelay] = useState<string>("150");
  const [stepExpectMode, setStepExpectMode] = useState<MatchMode>("text");
  const [stepExpectPattern, setStepExpectPattern] = useState("");
  const [stepTimeout, setStepTimeout] = useState<string>("1000");
  const [stepError, setStepError] = useState<string | null>(null);

  useEffect(() => {
    if (sequences.length > 0 && !sequences.some((q) => q.id === selectedSeqId)) {
      setSelectedSeqId(sequences[0].id);
    }
  }, [sequences, selectedSeqId]);

  const currentSeq = sequences.find((q) => q.id === selectedSeqId) ?? sequences[0] ?? null;

  const updateCurrentSeq = (patch: Partial<CommandSequence>) => {
    if (!currentSeq) return Promise.resolve(false);
    const next = sequences.map((q) =>
      q.id === currentSeq.id ? { ...q, ...patch } : q
    );
    return saveSequencesList(next);
  };

  const handleCreateSequence = () => {
    const fresh: CommandSequence = {
      id: `seq-${Date.now()}`,
      name: `测试序列 ${sequences.length + 1}`,
      loops: 1,
      stopOnFail: true,
      steps: [],
    };
    void saveSequencesList([...sequences, fresh]);
    setSelectedSeqId(fresh.id);
    setAddingStep(true);
  };

  const handleDeleteSequence = () => {
    if (!currentSeq) return;
    const remaining = sequences.filter((q) => q.id !== currentSeq.id);
    void saveSequencesList(remaining);
    setSelectedSeqId(remaining[0]?.id ?? "");
  };

  const handleAddStep = async () => {
    if (!currentSeq) return;
    const trimmedPayload = stepPayload.trim();
    if (!trimmedPayload) return;
    try {
      await previewPayload(trimmedPayload, stepMode, stepChecksum, stepEnding);
    } catch (err) {
      setStepError(`发送内容无效：${String(err)}`);
      return;
    }
    const trimmedExpect = stepExpectPattern.trim();
    if (trimmedExpect.length > 0) {
      const expectErr = validateMatchPattern(stepExpectMode, trimmedExpect);
      if (expectErr) {
        setStepError(`期望应答无效：${expectErr}`);
        return;
      }
    }
    const step: SequenceStep = {
      id: `step-${Date.now()}-${Math.random().toString(36).slice(2, 5)}`,
      name: stepName.trim() || `步骤 ${currentSeq.steps.length + 1}`,
      enabled: true,
      payload: trimmedPayload,
      mode: stepMode,
      checksum: stepChecksum,
      ending: stepEnding,
      delayMs: Math.max(0, Math.min(3_600_000, Number.parseInt(stepDelay, 10) || 0)),
      expectMode: stepExpectMode,
      expectPattern: trimmedExpect,
      timeoutMs: Math.max(50, Math.min(3_600_000, Number.parseInt(stepTimeout, 10) || 1000)),
    };
    const saved = await updateCurrentSeq({ steps: [...currentSeq.steps, step] });
    if (saved) {
      setStepName("");
      setStepPayload("");
      setStepExpectPattern("");
      setStepError(null);
      setAddingStep(false);
    }
  };

  const moveStep = (idx: number, dir: -1 | 1) => {
    if (!currentSeq) return;
    const target = idx + dir;
    if (target < 0 || target >= currentSeq.steps.length) return;
    const steps = [...currentSeq.steps];
    [steps[idx], steps[target]] = [steps[target], steps[idx]];
    updateCurrentSeq({ steps });
  };

  const runState =
    session.sequenceState && currentSeq && session.sequenceState.sequenceId === currentSeq.id
      ? session.sequenceState
      : null;

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      {/* Header */}
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <span className="text-[13px] font-semibold text-[#f0f2f6]">指令序列 / 产测流</span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={handleCreateSequence}
            title="新建指令序列"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Plus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("sequence")}
            title="收起面板"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Minus className="w-4 h-4" />
          </button>
        </div>
      </div>

      {!currentSeq ? (
        <div className="flex-1 flex flex-col items-center justify-center p-4 text-center text-[12px] text-[#9aa1ae] gap-2">
          <div>暂无指令序列</div>
          <button
            type="button"
            onClick={handleCreateSequence}
            className="px-3 h-[28px] rounded-[6px] bg-[#4582f7] text-white font-medium cursor-pointer"
          >
            新建测试序列
          </button>
        </div>
      ) : (
        <>
          {/* Sequence selector + config */}
          <div className="p-2.5 bg-[#202228] border-b border-[#383c46] space-y-2 text-[12px]">
            <div className="flex items-center gap-1.5">
              <select
                value={currentSeq.id}
                disabled={session.sequenceRunning}
                onChange={(e) => setSelectedSeqId(e.target.value)}
                className="flex-1 min-w-0 h-[28px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none cursor-pointer"
              >
                {sequences.map((q) => (
                  <option key={q.id} value={q.id} className="bg-[#2a2d34]">
                    {q.name} ({q.steps.length}步)
                  </option>
                ))}
              </select>
              <button
                type="button"
                disabled={session.sequenceRunning}
                onClick={handleDeleteSequence}
                title="删除当前序列"
                className="w-[28px] h-[28px] rounded-[5px] flex items-center justify-center text-[#aeb4c0] hover:bg-[#4a262c] hover:text-[#ff8a95] disabled:opacity-40 cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>

            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <span className="text-[#aeb4c0]">循环</span>
                <input
                  type="number"
                  min={0}
                  max={9999}
                  disabled={session.sequenceRunning}
                  value={currentSeq.loops}
                  onChange={(e) =>
                    void updateCurrentSeq({
                      loops: Math.max(
                        0,
                        Math.min(9999, Number.parseInt(e.target.value, 10) || 0)
                      ),
                    })
                  }
                  title="循环次数（0 表示无限循环直到手动停止）"
                  className="w-[54px] h-[26px] px-1.5 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-right text-[#f0f2f6]"
                />
                <span className="text-[11px] text-[#9aa1ae]">(0=无限)</span>
              </div>

              <label className="flex items-center gap-1.5 text-[#c5cad4] cursor-pointer">
                <input
                  type="checkbox"
                  disabled={session.sequenceRunning}
                  checked={currentSeq.stopOnFail}
                  onChange={(e) =>
                    updateCurrentSeq({ stopOnFail: e.target.checked })
                  }
                  className="accent-[#4582f7] cursor-pointer"
                />
                <span>失败即停</span>
              </label>
            </div>

            {/* Run / Stop + Add Step */}
            <div className="flex gap-1.5">
              {session.sequenceRunning ? (
                <button
                  type="button"
                  onClick={() => stopSequence(session.id)}
                  className="flex-1 h-[30px] rounded-[6px] bg-[#4a262c] border border-[#783d46] text-[#ff8a95] font-medium flex items-center justify-center gap-1.5 hover:bg-[#5c2f36] cursor-pointer"
                >
                  <Square className="w-3.5 h-3.5 fill-current" />
                  <span>停止序列</span>
                </button>
              ) : (
                <button
                  type="button"
                  disabled={!connected || currentSeq.steps.length === 0}
                  onClick={() => void runSequence(session.id, currentSeq.id)}
                  className="flex-1 h-[30px] rounded-[6px] bg-[#1f3d2b] border border-[#34694a] text-[#66e098] font-medium flex items-center justify-center gap-1.5 hover:bg-[#274d36] disabled:opacity-45 disabled:cursor-not-allowed cursor-pointer"
                >
                  <Play className="w-3.5 h-3.5 fill-current" />
                  <span>运行序列</span>
                </button>
              )}

              <button
                type="button"
                disabled={session.sequenceRunning}
                onClick={() => setAddingStep((v) => !v)}
                className="px-2.5 h-[30px] rounded-[6px] bg-[#2c2f37] border border-[#464b58] text-[#e2e5ec] hover:bg-[#353944] disabled:opacity-45 cursor-pointer"
              >
                + 步骤
              </button>
            </div>

            {runState && (
              <div className="px-2 py-1.5 rounded-[5px] bg-[#1b1d22] border border-[#383c46] flex items-center justify-between font-mono-ide text-[11.5px]">
                <span className="text-[#c5cad4] truncate">{runState.summary}</span>
                <span className="shrink-0 flex items-center gap-2">
                  <span className="text-[#66e098]">✓{runState.passCount}</span>
                  <span className="text-[#ff8a95]">✗{runState.failCount}</span>
                </span>
              </div>
            )}
          </div>

          {/* Add Step Inline Form */}
          {addingStep && (
            <div className="p-2.5 bg-[#1e2026] border-b border-[#383c46] space-y-1.5 text-[12px]">
              <input
                type="text"
                value={stepName}
                onChange={(e) => setStepName(e.target.value)}
                placeholder="步骤名称，如：版本查询"
                className="w-full h-[27px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[#f0f2f6]"
              />
              <div className="flex gap-1.5">
                <select
                  value={stepMode}
                  onChange={(e) => {
                    const m = e.target.value as DataMode;
                    setStepMode(m);
                    setStepEnding(m === "T" ? 1 : 0);
                  }}
                  className="w-[72px] h-[27px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[#e2e5ec]"
                >
                  <option value="T">UTF-8</option>
                  <option value="H">HEX</option>
                  <option value="D">DEC</option>
                </select>
                <input
                  type="text"
                  value={stepPayload}
                  onChange={(e) => {
                    setStepPayload(e.target.value);
                    setStepError(null);
                  }}
                  placeholder="发送内容"
                  className="flex-1 min-w-0 h-[27px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[#f0f2f6]"
                />
              </div>
              <div className="grid grid-cols-3 gap-1.5">
                <select
                  value={stepChecksum}
                  onChange={(e) => setStepChecksum(e.target.value as ChecksumMode)}
                  className="h-[26px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[11.5px] text-[#e2e5ec]"
                >
                  <option value="N">无校验</option>
                  <option value="X">XOR-8</option>
                  <option value="S">SUM-8</option>
                  <option value="C">CRC-16</option>
                </select>
                <select
                  value={stepEnding}
                  onChange={(e) => setStepEnding(Number(e.target.value))}
                  className="h-[26px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[11.5px] text-[#e2e5ec]"
                >
                  {ENDING_LABEL.map((l, i) => (
                    <option key={l} value={i}>
                      尾: {l}
                    </option>
                  ))}
                </select>
                <input
                  type="text"
                  value={stepDelay}
                  onChange={(e) => setStepDelay(e.target.value)}
                  placeholder="步后延时ms"
                  title="步骤完成后延时 (ms)"
                  className="h-[26px] px-1.5 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[11.5px] text-right text-[#f0f2f6]"
                />
              </div>
              <div className="flex gap-1.5">
                <select
                  value={stepExpectMode}
                  onChange={(e) => setStepExpectMode(e.target.value as MatchMode)}
                  className="w-[72px] h-[27px] px-1 rounded-[5px] bg-[#2a2d34] border border-[#464b58] text-[11.5px] text-[#e2e5ec]"
                >
                  <option value="text">等文本</option>
                  <option value="hex">等HEX</option>
                  <option value="regex">等正则</option>
                </select>
                <input
                  type="text"
                  value={stepExpectPattern}
                  onChange={(e) => {
                    setStepExpectPattern(e.target.value);
                    setStepError(null);
                  }}
                  placeholder="期望应答（留空则不校验）"
                  className="flex-1 min-w-0 h-[27px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[#f0f2f6]"
                />
                <input
                  type="text"
                  value={stepTimeout}
                  onChange={(e) => setStepTimeout(e.target.value)}
                  title="等待超时 (ms)"
                  className="w-[54px] h-[27px] px-1.5 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[11.5px] text-right text-[#f0f2f6]"
                />
              </div>
              {stepError && <div className="text-[11.5px] text-[#ff9aa4]">{stepError}</div>}
              <div className="flex justify-end gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    setAddingStep(false);
                    setStepError(null);
                  }}
                  className="px-2.5 h-[25px] rounded-[5px] bg-[#2c2f37] text-[#c5cad4] cursor-pointer"
                >
                  取消
                </button>
                <button
                  type="button"
                  disabled={!stepPayload.trim()}
                  onClick={() => void handleAddStep()}
                  className="px-3 h-[25px] rounded-[5px] bg-[#4582f7] text-white font-medium disabled:opacity-40 cursor-pointer"
                >
                  添加
                </button>
              </div>
            </div>
          )}

          {/* Steps List */}
          <div className="flex-1 overflow-y-auto p-2.5 space-y-1.5">
            {currentSeq.steps.map((step, idx) => {
              const st = runState?.stepStatuses[step.id];
              return (
                <div
                  key={step.id}
                  className={`p-2 rounded-[6px] border space-y-1 ${
                    st?.status === "running"
                      ? "bg-[#263248] border-[#4582f7]"
                      : st?.status === "fail"
                        ? "bg-[#362025] border-[#783d46]"
                        : "bg-[#1e2026] border-[#383c46]"
                  } ${!step.enabled ? "opacity-55" : ""}`}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <input
                        type="checkbox"
                        disabled={session.sequenceRunning}
                        checked={step.enabled}
                        onChange={() => {
                          const steps = currentSeq.steps.map((x) =>
                            x.id === step.id ? { ...x, enabled: !x.enabled } : x
                          );
                          updateCurrentSeq({ steps });
                        }}
                        className="accent-[#4582f7] cursor-pointer"
                      />
                      {st?.status === "running" ? (
                        <Loader2 className="w-3.5 h-3.5 text-[#7cc0ff] animate-spin shrink-0" />
                      ) : st?.status === "pass" ? (
                        <CheckCircle2 className="w-3.5 h-3.5 text-[#66e098] shrink-0" />
                      ) : st?.status === "fail" ? (
                        <XCircle className="w-3.5 h-3.5 text-[#ff8a95] shrink-0" />
                      ) : (
                        <Circle className="w-3.5 h-3.5 text-[#6f7685] shrink-0" />
                      )}
                      <span className="text-[12.5px] font-medium text-[#f0f2f6] truncate">
                        {idx + 1}. {step.name}
                      </span>
                    </div>

                    <div className="flex items-center gap-0.5 shrink-0">
                      {st?.detail && (
                        <span
                          className={`text-[10.5px] font-mono-ide mr-1 ${
                            st.status === "fail" ? "text-[#ff9aa4]" : "text-[#66e098]"
                          }`}
                        >
                          {st.detail}
                        </span>
                      )}
                      {!session.sequenceRunning && (
                        <>
                          <button
                            type="button"
                            onClick={() => moveStep(idx, -1)}
                            disabled={idx === 0}
                            className="p-0.5 rounded text-[#9aa1ae] hover:text-white disabled:opacity-25 cursor-pointer"
                          >
                            <ArrowUp className="w-3 h-3" />
                          </button>
                          <button
                            type="button"
                            onClick={() => moveStep(idx, 1)}
                            disabled={idx === currentSeq.steps.length - 1}
                            className="p-0.5 rounded text-[#9aa1ae] hover:text-white disabled:opacity-25 cursor-pointer"
                          >
                            <ArrowDown className="w-3 h-3" />
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              updateCurrentSeq({
                                steps: currentSeq.steps.filter((x) => x.id !== step.id),
                              })
                            }
                            className="p-0.5 rounded text-[#9aa1ae] hover:text-[#ff8a95] cursor-pointer"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        </>
                      )}
                    </div>
                  </div>

                  <div className="pl-5 font-mono-ide text-[11.5px] text-[#aeb4c0] space-y-0.5">
                    <div className="truncate text-[#d4d8e1]">
                      <span className="text-[#f5b971]">[{MODE_TAG[step.mode]}]</span>{" "}
                      {step.payload}
                      <span className="text-[#8e95a3] ml-1.5">
                        +{step.delayMs}ms
                      </span>
                    </div>
                    {step.expectPattern && (
                      <div className="truncate text-[#7cc0ff]">
                        期望: {step.expectPattern}{" "}
                        <span className="text-[#8e95a3]">({step.timeoutMs}ms)</span>
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}

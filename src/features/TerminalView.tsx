import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDownToLine,
  Clock,
  Copy,
  Download,
  Highlighter,
  Plus,
  Radio,
  RotateCcw,
  Search,
  Snowflake,
  Trash2,
  X,
} from "lucide-react";
import {
  formatAsciiPreview,
  formatPacketText,
  updateFilteredPackets,
  type PacketFilterCache,
} from "../lib/format";
import { HIGHLIGHT_STYLES } from "../lib/highlight";
import { highlightTexts, validateHighlightPattern } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
import type {
  DirectionFilter,
  HighlightColor,
  HighlightedLine,
  ViewMode,
} from "../types/serial";

const MAX_HIGHLIGHT_CACHE_ENTRIES = 1024;

function plainLine(text: string): HighlightedLine {
  return { segments: [{ text, color: null }], primaryColor: null };
}

export function TerminalView() {
  const session = useActiveSession((s) => ({
    id: s.id,
    port: s.port,
    status: s.status,
    packets: s.packets,
    frozenPackets: s.frozenPackets,
    selectedPacketId: s.selectedPacketId,
    viewMode: s.viewMode,
    directionFilter: s.directionFilter,
    textEncoding: s.textEncoding,
    showTime: s.showTime,
    follow: s.follow,
    searchQuery: s.searchQuery,
    searchOpen: s.searchOpen,
    frameMode: s.frameMode,
    frameTimeoutMs: s.frameTimeoutMs,
    captureActive: s.captureActive,
  }));
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const clearLog = useWorkbenchStore((s) => s.clearLog);
  const toggleFreeze = useWorkbenchStore((s) => s.toggleFreeze);
  const copyLog = useWorkbenchStore((s) => s.copyLog);
  const exportSessionLog = useWorkbenchStore((s) => s.exportSessionLog);
  const toggleCapture = useWorkbenchStore((s) => s.toggleCapture);
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);
  const setFraming = useWorkbenchStore((s) => s.setFraming);
  const rightPanel = useWorkbenchStore((s) => s.rightPanel);
  const highlightRules = useWorkbenchStore((s) => s.highlightRules);
  const highlightEnabled = useWorkbenchStore((s) => s.highlightEnabled);
  const highlightVersion = useWorkbenchStore((s) => s.highlightVersion);
  const setHighlightEnabled = useWorkbenchStore((s) => s.setHighlightEnabled);
  const addHighlightRule = useWorkbenchStore((s) => s.addHighlightRule);
  const toggleHighlightRule = useWorkbenchStore((s) => s.toggleHighlightRule);
  const deleteHighlightRule = useWorkbenchStore((s) => s.deleteHighlightRule);
  const resetHighlightRules = useWorkbenchStore((s) => s.resetHighlightRules);

  const [exportOpen, setExportOpen] = useState(false);
  const [highlightOpen, setHighlightOpen] = useState(false);
  const [newPattern, setNewPattern] = useState("");
  const [newIsRegex, setNewIsRegex] = useState(false);
  const [newColor, setNewColor] = useState<HighlightColor>("blue");
  const [ruleError, setRuleError] = useState<string | null>(null);
  const [, setHighlightTick] = useState(0);

  const hasEnabledHighlights = useMemo(
    () => highlightEnabled && highlightRules.some((r) => r.enabled && r.pattern.trim().length > 0),
    [highlightEnabled, highlightRules]
  );

  const highlightCacheRef = useRef<Map<string, HighlightedLine>>(new Map());
  const highlightCacheVersionRef = useRef<number>(highlightVersion);
  if (highlightCacheVersionRef.current !== highlightVersion) {
    highlightCacheRef.current.clear();
    highlightCacheVersionRef.current = highlightVersion;
  }

  const rawRows = session.frozenPackets ?? session.packets;
  const query = session.searchQuery.trim().toLowerCase();
  const isFiltered = session.directionFilter !== "all" || query.length > 0;
  const filterKey = [
    session.id,
    session.directionFilter,
    query,
    session.viewMode,
    session.textEncoding,
  ].join("\0");
  const filterCacheRef = useRef<PacketFilterCache | null>(null);
  const rows = useMemo(() => {
    const cache = updateFilteredPackets(filterCacheRef.current, rawRows, {
      key: filterKey,
      direction: session.directionFilter,
      searchQuery: session.searchQuery,
      viewMode: session.viewMode,
      textEncoding: session.textEncoding,
    });
    filterCacheRef.current = cache;
    return cache.rows;
  }, [
    rawRows,
    filterKey,
    session.directionFilter,
    session.searchQuery,
    session.viewMode,
    session.textEncoding,
  ]);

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

  const virtualItems = virtualizer.getVirtualItems();
  const isSplitView = session.viewMode === "S";
  const missingHighlightTexts: string[] = [];
  if (hasEnabledHighlights && virtualItems.length > 0) {
    const seen = new Set<string>();
    const cache = highlightCacheRef.current;
    for (const vRow of virtualItems) {
      const pkt = rows[vRow.index];
      if (!pkt) continue;
      const body = isSplitView
        ? formatPacketText(pkt.bytes, "H")
        : formatPacketText(pkt.bytes, session.viewMode, session.textEncoding);
      if (body.length > 0 && !cache.has(body) && !seen.has(body)) {
        seen.add(body);
        missingHighlightTexts.push(body);
      }
      if (isSplitView) {
        const ascii = formatAsciiPreview(pkt.bytes);
        if (ascii.length > 0 && !cache.has(ascii) && !seen.has(ascii)) {
          seen.add(ascii);
          missingHighlightTexts.push(ascii);
        }
      }
    }
  }
  const missingHighlightKey = missingHighlightTexts.join("\0");

  useEffect(() => {
    if (!hasEnabledHighlights || missingHighlightTexts.length === 0) return;
    let cancelled = false;
    const requestedVersion = highlightVersion;
    const batch = missingHighlightTexts;
    void highlightTexts(batch)
      .then((results) => {
        if (cancelled || highlightCacheVersionRef.current !== requestedVersion) {
          return;
        }
        const cache = highlightCacheRef.current;
        for (let i = 0; i < batch.length && i < results.length; i++) {
          cache.set(batch[i], results[i]);
        }
        while (cache.size > MAX_HIGHLIGHT_CACHE_ENTRIES) {
          const oldest = cache.keys().next().value;
          if (oldest === undefined) break;
          cache.delete(oldest);
        }
        setHighlightTick((t) => t + 1);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [hasEnabledHighlights, highlightVersion, missingHighlightKey]);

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

          <div
            role="group"
            aria-label="收发方向筛选"
            className="flex items-center p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46] shrink-0"
          >
            {(
              [
                ["全部", "all", "显示全部 TX 和 RX 记录"],
                ["RX", "rx", "只看接收 (RX) 记录"],
                ["TX", "tx", "只看发送 (TX) 记录"],
              ] as [string, DirectionFilter, string][]
            ).map(([label, dir, tip]) => {
              const active = session.directionFilter === dir;
              const activeClass =
                dir === "rx"
                  ? "bg-[#213a58] text-[#7cc0ff]"
                  : dir === "tx"
                    ? "bg-[#463421] text-[#f5b971]"
                    : "bg-[#35568f] text-white";
              return (
                <button
                  key={dir}
                  type="button"
                  title={tip}
                  onClick={() =>
                    updateSession(session.id, { directionFilter: dir })
                  }
                  className={`h-[24px] px-2 rounded-[4px] text-[12px] font-mono-ide font-medium transition-colors cursor-pointer ${
                    active ? activeClass : "text-[#aeb4c0] hover:text-white"
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>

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

          {/* Highlight rules popover */}
          <div className="relative">
            <ToolbarToggle
              active={hasEnabledHighlights}
              title="管理终端关键字/正则高亮规则"
              onClick={() => setHighlightOpen((v) => !v)}
            >
              <Highlighter className="w-3.5 h-3.5" />
              <span>高亮</span>
            </ToolbarToggle>

            {highlightOpen && (
              <>
                <div
                  className="fixed inset-0 z-40"
                  onClick={() => setHighlightOpen(false)}
                />
                <div className="absolute left-0 top-[30px] z-50 w-[340px] rounded-[8px] bg-[#2a2d34] border border-[#4b505d] shadow-2xl p-3 space-y-2.5 text-[12px]">
                  <div className="flex items-center justify-between pb-2 border-b border-[#383c46]">
                    <div className="flex items-center gap-2">
                      <span className="font-semibold text-[#f0f2f6]">关键字高亮规则</span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={highlightEnabled}
                        onClick={() => setHighlightEnabled(!highlightEnabled)}
                        className={`w-[32px] h-[17px] rounded-full p-0.5 transition-colors cursor-pointer ${
                          highlightEnabled ? "bg-[#4582f7]" : "bg-[#434856]"
                        }`}
                      >
                        <span
                          className={`block w-[13px] h-[13px] rounded-full bg-white transition-transform ${
                            highlightEnabled ? "translate-x-[15px]" : "translate-x-0"
                          }`}
                        />
                      </button>
                    </div>
                    <button
                      type="button"
                      onClick={() => void resetHighlightRules()}
                      title="恢复默认规则 (ERROR / WARN / OK)"
                      className="px-1.5 py-0.5 rounded flex items-center gap-1 text-[11.5px] text-[#aeb4c0] hover:bg-[#363a45] hover:text-white cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      <span>重置</span>
                    </button>
                  </div>

                  {/* Rule list */}
                  <div className="max-h-[180px] overflow-y-auto space-y-1">
                    {highlightRules.map((rule) => (
                      <div
                        key={rule.id}
                        className="px-2 py-1.5 rounded-[5px] bg-[#202228] border border-[#383c46] flex items-center gap-2"
                      >
                        <input
                          type="checkbox"
                          checked={rule.enabled}
                          onChange={() => void toggleHighlightRule(rule.id)}
                          className="accent-[#4582f7] cursor-pointer"
                        />
                        <span
                          className={`w-2.5 h-2.5 rounded-full shrink-0 ${HIGHLIGHT_STYLES[rule.color].dot}`}
                        />
                        <span className="flex-1 font-mono-ide text-[12px] text-[#f0f2f6] truncate">
                          {rule.pattern}
                        </span>
                        {rule.isRegex && (
                          <span className="px-1 rounded bg-[#313540] text-[10px] font-mono-ide text-[#aeb4c0]">
                            .*
                          </span>
                        )}
                        <button
                          type="button"
                          onClick={() => void deleteHighlightRule(rule.id)}
                          title="删除规则"
                          className="p-0.5 rounded text-[#9aa1ae] hover:text-[#ff8a95] hover:bg-[#4a262c] cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    ))}
                  </div>

                  {/* Add rule form */}
                  <div className="pt-2 border-t border-[#383c46] space-y-1.5">
                    <div className="flex gap-1.5">
                      <input
                        type="text"
                        value={newPattern}
                        onChange={(e) => {
                          setNewPattern(e.target.value);
                          setRuleError(null);
                        }}
                        placeholder="输入关键字或正则，如 AA 55"
                        className="flex-1 min-w-0 h-[28px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] font-mono-ide text-[12px] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => setNewIsRegex((v) => !v)}
                        title="切换正则模式"
                        className={`px-2 h-[28px] rounded-[5px] font-mono-ide text-[11.5px] border cursor-pointer ${
                          newIsRegex
                            ? "bg-[#35568f] border-[#4f78bf] text-white"
                            : "bg-[#1b1d22] border-[#464b58] text-[#aeb4c0]"
                        }`}
                      >
                        .*
                      </button>
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5">
                        {(["red", "amber", "green", "blue", "purple"] as HighlightColor[]).map(
                          (c) => (
                            <button
                              key={c}
                              type="button"
                              onClick={() => setNewColor(c)}
                              title={`配色：${HIGHLIGHT_STYLES[c].label}`}
                              className={`w-5 h-5 rounded-full flex items-center justify-center cursor-pointer border ${
                                newColor === c
                                  ? "border-white scale-110"
                                  : "border-transparent opacity-70 hover:opacity-100"
                              }`}
                            >
                              <span
                                className={`w-3.5 h-3.5 rounded-full ${HIGHLIGHT_STYLES[c].dot}`}
                              />
                            </button>
                          )
                        )}
                      </div>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            await validateHighlightPattern(newPattern, newIsRegex);
                          } catch (err) {
                            setRuleError(String(err));
                            return;
                          }
                          const saved = await addHighlightRule({
                            pattern: newPattern.trim(),
                            isRegex: newIsRegex,
                            color: newColor,
                            enabled: true,
                          });
                          if (saved) {
                            setNewPattern("");
                            setRuleError(null);
                          }
                        }}
                        className="h-[26px] px-2.5 rounded-[5px] bg-[#4582f7] hover:bg-[#5991ff] text-white text-[12px] font-medium flex items-center gap-1 cursor-pointer"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        <span>添加</span>
                      </button>
                    </div>
                    {ruleError && (
                      <div className="text-[11px] text-[#ff9aa4]">{ruleError}</div>
                    )}
                  </div>
                </div>
              </>
            )}
          </div>

          <div className="h-[16px] w-[1px] bg-[#383c46]" />

          <select
            aria-label="接收分帧模式"
            title="接收分帧方式：按换行符 \\n 切行、按空闲超时合并二进制帧，或原始直出"
            disabled={session.status === "opening" || session.status === "reconnecting"}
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
          <span
            className={`text-[12px] font-mono-ide mr-1 ${
              isFiltered ? "text-[#7cc0ff]" : "text-[#aeb4c0]"
            }`}
            title={
              isFiltered
                ? `已筛选显示 ${rows.length} 帧（总计 ${rawRows.length} 帧）`
                : `共 ${rows.length} 帧`
            }
          >
            {isFiltered ? `${rows.length} / ${rawRows.length} 帧` : `${rows.length} 帧`}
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
          rawRows.length > 0 && isFiltered ? (
            <div className="h-full flex flex-col items-center justify-center gap-3 select-none">
              <div className="text-[14px] text-[#cfd5e0]">
                当前筛选条件下无匹配帧（已隐藏 {rawRows.length} 帧
                {session.directionFilter !== "all"
                  ? `，仅看 ${session.directionFilter.toUpperCase()}`
                  : ""}
                ）
              </div>
              <button
                type="button"
                onClick={() =>
                  updateSession(session.id, {
                    directionFilter: "all",
                    searchQuery: "",
                  })
                }
                className="h-[28px] px-3 rounded-[5px] bg-[#313644] hover:bg-[#3d4456] border border-[#4b505d] text-[12.5px] text-[#f0f2f6] cursor-pointer"
              >
                恢复显示全部
              </button>
            </div>
          ) : (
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
          )
        ) : (
          <div
            style={{
              height: `${virtualizer.getTotalSize()}px`,
              width: "100%",
              position: "relative",
            }}
          >
            {virtualItems.map((vRow) => {
              const pkt = rows[vRow.index];
              const selected = pkt.id === session.selectedPacketId;
              const isSplit = isSplitView;
              const body = isSplit
                ? formatPacketText(pkt.bytes, "H")
                : formatPacketText(
                    pkt.bytes,
                    session.viewMode,
                    session.textEncoding
                  );
              const ascii = isSplit ? formatAsciiPreview(pkt.bytes) : null;
              const bodyHighlight = hasEnabledHighlights
                ? (highlightCacheRef.current.get(body) ?? plainLine(body))
                : plainLine(body);
              const asciiHighlight =
                ascii !== null
                  ? hasEnabledHighlights
                    ? (highlightCacheRef.current.get(ascii) ?? plainLine(ascii))
                    : plainLine(ascii)
                  : null;
              const rowHighlightColor =
                bodyHighlight.primaryColor ?? asciiHighlight?.primaryColor ?? null;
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
                    rowHighlightColor ? HIGHLIGHT_STYLES[rowHighlightColor].rowBorder : ""
                  } ${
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
                    {bodyHighlight.segments.map((seg, i) =>
                      seg.color ? (
                        <span key={i} className={HIGHLIGHT_STYLES[seg.color].badge}>
                          {seg.text}
                        </span>
                      ) : (
                        <span key={i}>{seg.text}</span>
                      )
                    )}
                  </span>
                  {isSplit && ascii !== null && asciiHighlight && (
                    <span
                      className={`w-[210px] shrink-0 pl-3 border-l border-[#383c46] truncate select-text text-[13px] ${
                        pkt.tx ? "text-[#e5c294]" : "text-[#9fd0ff]"
                      }`}
                      title={ascii}
                    >
                      {asciiHighlight.segments.map((seg, i) =>
                        seg.color ? (
                          <span key={i} className={HIGHLIGHT_STYLES[seg.color].badge}>
                            {seg.text}
                          </span>
                        ) : (
                          <span key={i}>{seg.text}</span>
                        )
                      )}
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

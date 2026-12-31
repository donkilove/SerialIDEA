import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  Download,
  Pause,
  Play,
  Trash2,
  X,
} from "lucide-react";
import {
  appendNewPacketSamples,
  buildPlotCsv,
  PLOT_COLORS,
  PlotStreamDecoder,
  type PlotProtocol,
  type PlotSeries,
} from "../lib/plotter";
import { buildTimestampFilename } from "../lib/format";
import * as ipc from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";

const WINDOW_SIZES = [100, 300, 500, 1000, 2000] as const;
const EMPTY_PLOT_SERIES: PlotSeries = { channels: [], samples: [] };

export function PlotterView({ height }: { height: number }) {
  const session = useActiveSession((s) => ({
    id: s.id,
    packets: s.packets,
  }));
  const setPlotterOpen = useWorkbenchStore((s) => s.setPlotterOpen);
  const showToast = useWorkbenchStore((s) => s.showToast);

  const [protocol, setProtocol] = useState<PlotProtocol>("auto");
  const [windowSize, setWindowSize] = useState<number>(300);
  const [paused, setPaused] = useState(false);
  const [hiddenChannels, setHiddenChannels] = useState<Record<string, boolean>>({});
  const [clearedAtId, setClearedAtId] = useState<number>(0);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [canvasSize, setCanvasSize] = useState({ w: 600, h: 180 });
  const frozenSeriesRef = useRef<PlotSeries | null>(null);
  const [liveSeries, setLiveSeries] = useState<PlotSeries>(EMPTY_PLOT_SERIES);
  const plotAccumulatorRef = useRef({
    sessionId: "",
    protocol: "auto" as PlotProtocol,
    clearedAtId: 0,
    processedThroughId: 0,
    series: EMPTY_PLOT_SERIES,
    decoder: new PlotStreamDecoder("auto"),
  });

  useEffect(() => {
    setPaused(false);
    frozenSeriesRef.current = null;
    setHoverIdx(null);
  }, [protocol]);

  useEffect(() => {
    setPaused(false);
    frozenSeriesRef.current = null;
    setClearedAtId(0);
    setHiddenChannels({});
    setHoverIdx(null);
  }, [session.id]);

  // Process only newly arrived packets; do not reparse the full history on every batch.
  useEffect(() => {
    const accumulator = plotAccumulatorRef.current;
    const latestPacketId =
      session.packets.length > 0 ? session.packets[session.packets.length - 1].id : 0;

    if (latestPacketId === 0) {
      accumulator.sessionId = session.id;
      accumulator.protocol = protocol;
      accumulator.clearedAtId = 0;
      accumulator.processedThroughId = 0;
      accumulator.series = EMPTY_PLOT_SERIES;
      accumulator.decoder = new PlotStreamDecoder(protocol);
      if (clearedAtId !== 0) setClearedAtId(0);
      setLiveSeries((prev) =>
        prev === EMPTY_PLOT_SERIES ? prev : EMPTY_PLOT_SERIES
      );
      return;
    }

    const effectiveClearedAtId =
      clearedAtId > latestPacketId ? 0 : clearedAtId;
    if (effectiveClearedAtId !== clearedAtId) {
      setClearedAtId(effectiveClearedAtId);
    }

    const reset =
      accumulator.sessionId !== session.id ||
      accumulator.protocol !== protocol ||
      accumulator.clearedAtId !== effectiveClearedAtId ||
      latestPacketId < accumulator.processedThroughId;

    if (reset) {
      accumulator.sessionId = session.id;
      accumulator.protocol = protocol;
      accumulator.clearedAtId = effectiveClearedAtId;
      accumulator.processedThroughId = effectiveClearedAtId;
      accumulator.series = EMPTY_PLOT_SERIES;
      accumulator.decoder = new PlotStreamDecoder(protocol);
    }

    const next = appendNewPacketSamples(
      accumulator.series,
      session.packets,
      accumulator.processedThroughId,
      protocol,
      accumulator.decoder
    );
    accumulator.series = next.series;
    accumulator.processedThroughId = next.processedThroughId;

    setLiveSeries((prev) => (prev === next.series ? prev : next.series));
  }, [session.id, session.packets, protocol, clearedAtId]);

  const series = paused && frozenSeriesRef.current ? frozenSeriesRef.current : liveSeries;

  const visibleSamples = useMemo(
    () =>
      series.samples.length > windowSize
        ? series.samples.slice(-windowSize)
        : series.samples,
    [series.samples, windowSize]
  );

  // Channel stats for legend
  const channelStats = useMemo(() => {
    return series.channels.map((name, idx) => {
      let min = Infinity;
      let max = -Infinity;
      let last: number | null = null;
      for (const s of visibleSamples) {
        const v = s.values[idx];
        if (v !== undefined && Number.isFinite(v)) {
          if (v < min) min = v;
          if (v > max) max = v;
          last = v;
        }
      }
      return {
        name,
        color: PLOT_COLORS[idx % PLOT_COLORS.length],
        hidden: !!hiddenChannels[name],
        min: Number.isFinite(min) ? min : null,
        max: Number.isFinite(max) ? max : null,
        last,
      };
    });
  }, [series.channels, visibleSamples, hiddenChannels]);

  // Observe container resize for crisp HiDPI rendering
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const { width, height: h } = entry.contentRect;
        if (width > 20 && h > 20) {
          setCanvasSize({ w: Math.floor(width), h: Math.floor(h) });
        }
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Draw waveform on Canvas
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const { w, h } = canvasSize;
    canvas.width = Math.floor(w * dpr);
    canvas.height = Math.floor(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Background
    ctx.fillStyle = "#1b1d22";
    ctx.fillRect(0, 0, w, h);

    const padL = 56;
    const padR = 14;
    const padT = 12;
    const padB = 22;
    const plotW = Math.max(10, w - padL - padR);
    const plotH = Math.max(10, h - padT - padB);

    // Compute global Y range across visible channels
    let yMin = Infinity;
    let yMax = -Infinity;
    for (let chIdx = 0; chIdx < series.channels.length; chIdx++) {
      if (hiddenChannels[series.channels[chIdx]]) continue;
      for (const s of visibleSamples) {
        const v = s.values[chIdx];
        if (v !== undefined && Number.isFinite(v)) {
          if (v < yMin) yMin = v;
          if (v > yMax) yMax = v;
        }
      }
    }

    if (!Number.isFinite(yMin) || !Number.isFinite(yMax)) {
      yMin = -1;
      yMax = 1;
    } else if (Math.abs(yMax - yMin) < 1e-9) {
      const margin = Math.max(1, Math.abs(yMax) * 0.2);
      yMin -= margin;
      yMax += margin;
    } else {
      const span = yMax - yMin;
      yMin -= span * 0.08;
      yMax += span * 0.08;
    }

    // Grid lines (4 horizontal, 6 vertical)
    ctx.strokeStyle = "#2b2f3a";
    ctx.lineWidth = 1;
    ctx.font = '11px "JetBrains Mono", Consolas, monospace';
    ctx.fillStyle = "#9aa1ae";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";

    const hSteps = 4;
    for (let i = 0; i <= hSteps; i++) {
      const y = padT + (plotH * i) / hSteps;
      ctx.beginPath();
      ctx.moveTo(padL, Math.round(y) + 0.5);
      ctx.lineTo(padL + plotW, Math.round(y) + 0.5);
      ctx.stroke();

      const val = yMax - ((yMax - yMin) * i) / hSteps;
      const label = Math.abs(val) >= 1000 ? val.toFixed(0) : val.toPrecision(4);
      ctx.fillText(label, padL - 6, y);
    }

    const vSteps = 6;
    for (let i = 0; i <= vSteps; i++) {
      const x = padL + (plotW * i) / vSteps;
      ctx.beginPath();
      ctx.moveTo(Math.round(x) + 0.5, padT);
      ctx.lineTo(Math.round(x) + 0.5, padT + plotH);
      ctx.stroke();
    }

    // Plot border
    ctx.strokeStyle = "#383c46";
    ctx.strokeRect(padL + 0.5, padT + 0.5, plotW - 1, plotH - 1);

    if (visibleSamples.length === 0) {
      ctx.fillStyle = "#9aa1ae";
      ctx.font = '12.5px "Segoe UI", "Microsoft YaHei UI", sans-serif';
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(
        "等待可解析的串口数值帧（支持 CSV、temp:25.4、VOFA+ FireWater / JustFloat）",
        padL + plotW / 2,
        padT + plotH / 2
      );
      return;
    }

    const n = visibleSamples.length;
    const xOf = (idx: number) =>
      n === 1 ? padL + plotW / 2 : padL + (plotW * idx) / (n - 1);
    const yOf = (val: number) =>
      padT + plotH - ((val - yMin) / (yMax - yMin)) * plotH;

    // Draw each visible channel curve
    ctx.save();
    ctx.beginPath();
    ctx.rect(padL, padT, plotW, plotH);
    ctx.clip();

    for (let chIdx = 0; chIdx < series.channels.length; chIdx++) {
      if (hiddenChannels[series.channels[chIdx]]) continue;
      ctx.strokeStyle = PLOT_COLORS[chIdx % PLOT_COLORS.length];
      ctx.lineWidth = 1.8;
      ctx.lineJoin = "round";
      ctx.beginPath();
      let started = false;
      for (let i = 0; i < n; i++) {
        const v = visibleSamples[i].values[chIdx];
        if (v === undefined || !Number.isFinite(v)) {
          started = false;
          continue;
        }
        const x = xOf(i);
        const y = yOf(v);
        if (!started) {
          ctx.moveTo(x, y);
          started = true;
        } else {
          ctx.lineTo(x, y);
        }
      }
      ctx.stroke();
    }

    // Hover cursor crosshair & points
    if (hoverIdx !== null && hoverIdx >= 0 && hoverIdx < n) {
      const cx = xOf(hoverIdx);
      ctx.strokeStyle = "rgba(240, 242, 246, 0.45)";
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(cx, padT);
      ctx.lineTo(cx, padT + plotH);
      ctx.stroke();
      ctx.setLineDash([]);

      for (let chIdx = 0; chIdx < series.channels.length; chIdx++) {
        if (hiddenChannels[series.channels[chIdx]]) continue;
        const v = visibleSamples[hoverIdx].values[chIdx];
        if (v !== undefined && Number.isFinite(v)) {
          ctx.fillStyle = PLOT_COLORS[chIdx % PLOT_COLORS.length];
          ctx.beginPath();
          ctx.arc(cx, yOf(v), 3.5, 0, Math.PI * 2);
          ctx.fill();
        }
      }
    }
    ctx.restore();

    // X-axis endpoints
    ctx.fillStyle = "#9aa1ae";
    ctx.font = '11px "JetBrains Mono", Consolas, monospace';
    ctx.textBaseline = "top";
    ctx.textAlign = "left";
    ctx.fillText(
      `#${visibleSamples[0].seq} (${visibleSamples[0].time})`,
      padL,
      padT + plotH + 5
    );
    ctx.textAlign = "right";
    ctx.fillText(
      `#${visibleSamples[n - 1].seq} (${visibleSamples[n - 1].time})`,
      padL + plotW,
      padT + plotH + 5
    );
  }, [canvasSize, series.channels, visibleSamples, hiddenChannels, hoverIdx]);

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (visibleSamples.length === 0) {
      setHoverIdx(null);
      return;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    const padL = 56;
    const padR = 14;
    const plotW = Math.max(10, rect.width - padL - padR);
    const relX = e.clientX - rect.left - padL;
    if (relX < 0 || relX > plotW) {
      setHoverIdx(null);
      return;
    }
    const idx =
      visibleSamples.length === 1
        ? 0
        : Math.round((relX / plotW) * (visibleSamples.length - 1));
    setHoverIdx(Math.max(0, Math.min(visibleSamples.length - 1, idx)));
  };

  const handleExportCsv = async () => {
    if (series.samples.length === 0) {
      showToast("当前没有可导出的波形数据", "info");
      return;
    }
    const path = await ipc.pickSaveFile(
      "导出波形数据 (.csv)",
      buildTimestampFilename("serialidea-plot", "csv")
    );
    if (!path) return;
    try {
      const written = await ipc.saveTextFile(path, buildPlotCsv(series));
      showToast(`已导出 CSV (${written} 字节)`, "success");
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const hoveredSample =
    hoverIdx !== null ? visibleSamples[hoverIdx] ?? null : null;

  return (
    <div
      style={{ height }}
      className="shrink-0 flex flex-col bg-[#24262c] border-b border-[#383c46] select-none"
    >
      {/* Plotter Toolbar */}
      <div className="h-[36px] shrink-0 px-3 flex items-center justify-between gap-2 border-b border-[#383c46]">
        <div className="flex items-center gap-2 min-w-0">
          <Activity className="w-4 h-4 text-[#5cd68d] shrink-0" />
          <span className="text-[12.5px] font-semibold text-[#f0f2f6]">
            实时波形
          </span>

          <select
            aria-label="波形协议"
            value={protocol}
            onChange={(e) => setProtocol(e.target.value as PlotProtocol)}
            className="h-[24px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[11.5px] font-mono-ide text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none cursor-pointer"
          >
            <option value="auto" className="bg-[#2a2d34]">
              协议: 自动 (CSV/VOFA)
            </option>
            <option value="text" className="bg-[#2a2d34]">
              协议: 文本 (CSV/KV/FireWater)
            </option>
            <option value="justfloat" className="bg-[#2a2d34]">
              协议: VOFA+ JustFloat
            </option>
          </select>

          <select
            aria-label="采样窗口点数"
            value={windowSize}
            onChange={(e) => setWindowSize(Number(e.target.value))}
            className="h-[24px] px-2 rounded-[5px] bg-[#1b1d22] border border-[#464b58] text-[11.5px] font-mono-ide text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none cursor-pointer"
          >
            {WINDOW_SIZES.map((sz) => (
              <option key={sz} value={sz} className="bg-[#2a2d34]">
                窗口: {sz} 点
              </option>
            ))}
          </select>

          <span className="text-[11.5px] font-mono-ide text-[#9aa1ae]">
            {series.samples.length} 点 · {series.channels.length} 通道
          </span>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => {
              if (!paused) {
                frozenSeriesRef.current = liveSeries;
                setPaused(true);
              } else {
                frozenSeriesRef.current = null;
                setPaused(false);
              }
            }}
            className={`h-[24px] px-2 rounded-[5px] flex items-center gap-1 text-[11.5px] border cursor-pointer ${
              paused
                ? "bg-[#463421] border-[#7a5a36] text-[#f5b971]"
                : "border-transparent text-[#c5cad4] hover:bg-[#313540] hover:text-white"
            }`}
          >
            {paused ? <Play className="w-3 h-3 fill-current" /> : <Pause className="w-3 h-3" />}
            <span>{paused ? "继续" : "暂停"}</span>
          </button>

          <button
            type="button"
            onClick={() => void handleExportCsv()}
            title="导出波形数据为 CSV"
            className="h-[24px] px-2 rounded-[5px] flex items-center gap-1 text-[11.5px] text-[#c5cad4] hover:bg-[#313540] hover:text-white cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" />
            <span>CSV</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const lastId =
                session.packets.length > 0
                  ? session.packets[session.packets.length - 1].id
                  : 0;
              setClearedAtId(lastId);
              frozenSeriesRef.current = null;
              setPaused(false);
            }}
            title="清空当前波形"
            className="w-[24px] h-[24px] rounded-[5px] flex items-center justify-center text-[#c5cad4] hover:bg-[#4a262c] hover:text-[#ff8a95] cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => setPlotterOpen(false)}
            title="关闭波形视图"
            className="w-[24px] h-[24px] rounded-[5px] flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Canvas Viewport */}
      <div ref={containerRef} className="relative flex-1 min-h-0 overflow-hidden">
        <canvas
          ref={canvasRef}
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoverIdx(null)}
          className="block w-full h-full cursor-crosshair"
        />

        {/* Hover Readout Tooltip */}
        {hoveredSample && (
          <div className="pointer-events-none absolute top-2 right-3 px-2.5 py-1.5 rounded-[6px] bg-[#2a2d34]/95 border border-[#4b505d] shadow-xl font-mono-ide text-[11.5px] space-y-0.5">
            <div className="text-[#9aa1ae]">
              #{hoveredSample.seq} · {hoveredSample.time}
            </div>
            {channelStats.map((ch, idx) => {
              if (ch.hidden) return null;
              const v = hoveredSample.values[idx];
              if (v === undefined || !Number.isFinite(v)) return null;
              return (
                <div key={ch.name} className="flex items-center justify-between gap-3">
                  <span className="flex items-center gap-1.5 text-[#e2e5ec]">
                    <span
                      className="w-2 h-2 rounded-full"
                      style={{ backgroundColor: ch.color }}
                    />
                    {ch.name}
                  </span>
                  <span className="text-white font-semibold">{v.toPrecision(6)}</span>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Channel Legend Bar */}
      {channelStats.length > 0 && (
        <div className="h-[28px] shrink-0 px-3 flex items-center gap-2 overflow-x-auto bg-[#202228] border-t border-[#383c46]">
          {channelStats.map((ch) => (
            <button
              key={ch.name}
              type="button"
              onClick={() =>
                setHiddenChannels((prev) => ({
                  ...prev,
                  [ch.name]: !prev[ch.name],
                }))
              }
              title={
                ch.min !== null && ch.max !== null
                  ? `点击显示/隐藏 · 范围 [${ch.min.toPrecision(5)}, ${ch.max.toPrecision(5)}]`
                  : "点击显示/隐藏通道"
              }
              className={`h-[20px] px-2 rounded-[4px] flex items-center gap-1.5 font-mono-ide text-[11.5px] border transition-opacity cursor-pointer shrink-0 ${
                ch.hidden
                  ? "opacity-40 bg-[#1b1d22] border-[#383c46] text-[#9aa1ae]"
                  : "bg-[#2a2d35] border-[#434856] text-[#f0f2f6]"
              }`}
            >
              <span
                className="w-2 h-2 rounded-full shrink-0"
                style={{ backgroundColor: ch.color }}
              />
              <span>{ch.name}</span>
              {ch.last !== null && (
                <span className="text-[#c5cad4]">{ch.last.toPrecision(5)}</span>
              )}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

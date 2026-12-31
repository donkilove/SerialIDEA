import type { PlotProtocol, PlotSample, PlotSeries } from "../types/serial";

export type { PlotProtocol, PlotSample, PlotSeries };

export const PLOT_COLORS = [
  "#5cd68d", // green
  "#7cc0ff", // sky blue
  "#f5b971", // amber
  "#ff707e", // coral red
  "#c084fc", // purple
  "#38bdf8", // cyan
  "#facc15", // yellow
  "#fb7185", // rose
];

export const MAX_PLOT_SAMPLES = 2000;

export const EMPTY_PLOT_SERIES: PlotSeries = { channels: [], samples: [] };

export function mergePlotSamples(
  current: PlotSeries,
  channels: string[],
  incoming: PlotSample[]
): PlotSeries {
  if (incoming.length === 0) return current;
  const lastSeq =
    current.samples.length > 0
      ? current.samples[current.samples.length - 1].seq
      : 0;
  const fresh = incoming.filter((sample) => sample.seq > lastSeq);
  if (fresh.length === 0) {
    if (channels.length > current.channels.length) {
      return { channels, samples: current.samples };
    }
    return current;
  }
  const combined =
    current.samples.length + fresh.length > MAX_PLOT_SAMPLES
      ? [...current.samples, ...fresh].slice(-MAX_PLOT_SAMPLES)
      : [...current.samples, ...fresh];
  return {
    channels: channels.length >= current.channels.length ? channels : current.channels,
    samples: combined,
  };
}

export function buildPlotCsv(series: PlotSeries): string {
  const header = ["seq", "time", ...series.channels].join(",");
  const lines = series.samples.map((s) => {
    const vals = series.channels.map((_, idx) => {
      const v = s.values[idx];
      return v !== undefined && v !== null && Number.isFinite(v) ? String(v) : "";
    });
    return [s.seq, s.time, ...vals].join(",");
  });
  return `${header}\n${lines.join("\n")}\n`;
}

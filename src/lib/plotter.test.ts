import { describe, expect, it } from "vitest";
import {
  buildPlotCsv,
  EMPTY_PLOT_SERIES,
  MAX_PLOT_SAMPLES,
  mergePlotSamples,
  type PlotSample,
} from "./plotter";

describe("plotter frontend helpers", () => {
  it("merges incremental plot samples by monotonic seq and ignores duplicates", () => {
    let series = mergePlotSamples(EMPTY_PLOT_SERIES, ["A"], [
      { seq: 1, time: "t1", values: [1] },
    ]);
    series = mergePlotSamples(series, ["A", "B"], [
      { seq: 1, time: "t1", values: [1] },
      { seq: 2, time: "t2", values: [2, 3] },
    ]);

    expect(series.channels).toEqual(["A", "B"]);
    expect(series.samples).toEqual([
      { seq: 1, time: "t1", values: [1] },
      { seq: 2, time: "t2", values: [2, 3] },
    ]);
  });

  it("caps merged samples at MAX_PLOT_SAMPLES", () => {
    const bulk: PlotSample[] = Array.from({ length: MAX_PLOT_SAMPLES + 25 }, (_, i) => ({
      seq: i + 1,
      time: `t${i + 1}`,
      values: [i],
    }));
    const series = mergePlotSamples(EMPTY_PLOT_SERIES, ["CH1"], bulk);
    expect(series.samples).toHaveLength(MAX_PLOT_SAMPLES);
    expect(series.samples[0].seq).toBe(26);
    expect(series.samples[series.samples.length - 1].seq).toBe(MAX_PLOT_SAMPLES + 25);
  });

  it("builds CSV in channel order with null/missing values left blank", () => {
    const csv = buildPlotCsv({
      channels: ["A", "B"],
      samples: [
        { seq: 1, time: "t1", values: [1, null] },
        { seq: 2, time: "t2", values: [2, 3] },
      ],
    });
    expect(csv).toBe("seq,time,A,B\n1,t1,1,\n2,t2,2,3\n");
  });
});

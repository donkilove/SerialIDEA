import { describe, expect, it } from "vitest";
import {
  appendNewPacketSamples,
  appendPlotSamples,
  buildPlotCsv,
  extractPlotFrames,
} from "./plotter";
import type { Packet } from "../types/serial";

function textBytes(text: string): number[] {
  return Array.from(new TextEncoder().encode(text));
}

function justFloatBytes(values: number[]): number[] {
  const dataBytes = values.length * 4;
  const buffer = new ArrayBuffer(dataBytes + 4);
  const view = new DataView(buffer);
  values.forEach((value, index) => view.setFloat32(index * 4, value, true));
  new Uint8Array(buffer, dataBytes, 4).set([0x00, 0x00, 0x80, 0x7f]);
  return Array.from(new Uint8Array(buffer));
}

describe("plotter parsers", () => {
  it("parses key-value and named FireWater lines", () => {
    expect(extractPlotFrames(textBytes("temp:25.4,hum=60.2\n"), "auto")).toEqual([
      { channels: ["temp", "hum"], values: [25.4, 60.2] },
    ]);
    expect(extractPlotFrames(textBytes("telemetry: 1.0, 2.5, -3\n"), "text")).toEqual([
      { channels: ["telemetry1", "telemetry2", "telemetry3"], values: [1, 2.5, -3] },
    ]);
  });

  it("parses little-endian VOFA JustFloat frames", () => {
    expect(extractPlotFrames(justFloatBytes([1.25, -2.5]), "justfloat")).toEqual([
      { channels: ["CH1", "CH2"], values: [1.25, -2.5] },
    ]);
  });

  it("incrementally processes only packets after the last id", () => {
    const packets: Packet[] = [
      { id: 10, time: "t10", tx: false, bytes: textBytes("1\n") },
      { id: 11, time: "t11", tx: true, bytes: textBytes("99\n") },
      { id: 12, time: "t12", tx: false, bytes: textBytes("2\n") },
    ];
    const first = appendNewPacketSamples(
      { channels: [], samples: [] },
      packets.slice(0, 2),
      0,
      "auto"
    );
    expect(first.processedThroughId).toBe(11);
    expect(first.series.samples).toHaveLength(1);

    const nextPacket: Packet = { id: 13, time: "t13", tx: false, bytes: textBytes("3\n") };
    const second = appendNewPacketSamples(
      first.series,
      [...packets, nextPacket],
      first.processedThroughId,
      "auto"
    );
    expect(second.processedThroughId).toBe(13);
    expect(second.series.samples.map((sample) => sample.values)).toEqual([[1], [2], [3]]);
  });

  it("aligns new channels and builds CSV in channel order", () => {
    let series = appendPlotSamples({ channels: [], samples: [] }, "t1", [
      { channels: ["A"], values: [1] },
    ]);
    series = appendPlotSamples(series, "t2", [{ channels: ["A", "B"], values: [2, 3] }]);

    expect(series.channels).toEqual(["A", "B"]);
    expect(series.samples.map((sample) => sample.values)).toEqual([
      [1],
      [2, 3],
    ]);
    expect(buildPlotCsv(series)).toBe("seq,time,A,B\n1,t1,1,\n2,t2,2,3\n");
  });
});

import { describe, expect, it } from "vitest";
import {
  appendNewPacketSamples,
  appendPlotSamples,
  buildPlotCsv,
  extractPlotFrames,
  PlotStreamDecoder,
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

  it.each([1, 4, 8, 12, 16, 19])(
    "parses a text telemetry line split at byte boundary %i",
    (splitAt) => {
      const payload = textBytes("temp:25.4,hum=60.2\n");
      const decoder = new PlotStreamDecoder("text");
      const first = decoder.append({
        id: 1,
        time: "t1",
        tx: false,
        bytes: payload.slice(0, splitAt),
      });
      const second = decoder.append({
        id: 2,
        time: "t2",
        tx: false,
        bytes: payload.slice(splitAt),
      });
      expect([...first, ...second]).toEqual([
        {
          channels: ["temp", "hum"],
          values: [25.4, 60.2],
          time: "t1",
        },
      ]);
    }
  );

  it.each([1, 2, 3, 4, 5, 6, 7])(
    "parses a JustFloat frame split at byte boundary %i",
    (splitAt) => {
      const payload = justFloatBytes([1.25]);
      const decoder = new PlotStreamDecoder("justfloat");
      const first = decoder.append({
        id: 1,
        time: "t1",
        tx: false,
        bytes: payload.slice(0, splitAt),
      });
      const second = decoder.append({
        id: 2,
        time: "t2",
        tx: false,
        bytes: payload.slice(splitAt),
      });
      expect([...first, ...second]).toEqual([
        { channels: ["CH1"], values: [1.25], time: "t1" },
      ]);
    }
  );

  it("keeps the first-fragment timestamp across multiple partial packets", () => {
    const decoder = new PlotStreamDecoder("text");
    expect(
      decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("temp:2") })
    ).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("5.") })
    ).toEqual([]);
    expect(
      decoder.append({ id: 3, time: "t3", tx: false, bytes: textBytes("4\n") })
    ).toEqual([{ channels: ["temp"], values: [25.4], time: "t1" }]);
  });

  it("resets line timestamps between complete lines in separate packets", () => {
    const decoder = new PlotStreamDecoder("text");
    expect(
      decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("1\n") })
    ).toEqual([{ channels: ["CH1"], values: [1], time: "t1" }]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("2\n") })
    ).toEqual([{ channels: ["CH1"], values: [2], time: "t2" }]);
  });

  it("assigns the packet timestamp only to lines that start in that packet", () => {
    const decoder = new PlotStreamDecoder("text");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("1\n2") })).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
    ]);
    expect(decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("3\n4\n") })).toEqual([
      { channels: ["CH1"], values: [23], time: "t1" },
      { channels: ["CH1"], values: [4], time: "t2" },
    ]);
  });

  it("assigns the split packet timestamp when the previous partial is only a number", () => {
    const decoder = new PlotStreamDecoder("text");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("1") })).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("2\n3\n") })
    ).toEqual([
      { channels: ["CH1"], values: [12], time: "t1" },
      { channels: ["CH1"], values: [3], time: "t2" },
    ]);
  });

  it("assigns separate timestamps to a completed old JustFloat frame and a new frame", () => {
    const firstFrame = justFloatBytes([1]);
    const secondFrame = justFloatBytes([2]);
    const decoder = new PlotStreamDecoder("justfloat");
    expect(
      decoder.append({ id: 1, time: "t1", tx: false, bytes: firstFrame.slice(0, 3) })
    ).toEqual([]);
    expect(
      decoder.append({
        id: 2,
        time: "t2",
        tx: false,
        bytes: [...firstFrame.slice(3), ...secondFrame],
      })
    ).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
      { channels: ["CH1"], values: [2], time: "t2" },
    ]);
  });

  it("bounds an unterminated text line", () => {
    const decoder = new PlotStreamDecoder("text");
    decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("A".repeat(70_000)) });
    const internals = decoder as unknown as { textLine: string };
    expect(internals.textLine.length).toBeLessThanOrEqual(64 * 1024);
  });

  it("detects auto text and JustFloat protocols across packet boundaries", () => {
    const textDecoder = new PlotStreamDecoder("auto");
    const textPayload = textBytes("temp:25.4\n");
    expect(
      textDecoder.append({ id: 1, time: "t1", tx: false, bytes: textPayload.slice(0, 5) })
    ).toEqual([]);
    expect(
      textDecoder.append({ id: 2, time: "t2", tx: false, bytes: textPayload.slice(5) })
    ).toEqual([{ channels: ["temp"], values: [25.4], time: "t1" }]);

    const binaryDecoder = new PlotStreamDecoder("auto");
    const binaryPayload = justFloatBytes([3.5]);
    expect(
      binaryDecoder.append({ id: 1, time: "t1", tx: false, bytes: binaryPayload.slice(0, 3) })
    ).toEqual([]);
    expect(
      binaryDecoder.append({ id: 2, time: "t2", tx: false, bytes: binaryPayload.slice(3) })
    ).toEqual([{ channels: ["CH1"], values: [3.5], time: "t1" }]);
  });

  it("does not reinterpret an aligned printable prefix as JustFloat", () => {
    const payload = [...textBytes("ABC\n"), ...justFloatBytes([1.25, -2.5])];
    const decoder = new PlotStreamDecoder("auto");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: payload })).toEqual([
      { channels: ["CH1", "CH2"], values: [1.25, -2.5], time: "t1" },
    ]);

    expect(extractPlotFrames([...textBytes("ABC\n"), ...justFloatBytes([1.25])], "auto")).toEqual([
      { channels: ["CH1"], values: [1.25] },
    ]);
  });

  it("resynchronizes after an unaligned printable prefix before JustFloat", () => {
    const firstFrame = justFloatBytes([1]);
    const secondFrame = justFloatBytes([2]);
    const prefix = textBytes("READY");
    const decoder = new PlotStreamDecoder("auto");
    expect(
      decoder.append({
        id: 1,
        time: "t1",
        tx: false,
        bytes: [...prefix, ...firstFrame, ...secondFrame],
      })
    ).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
      { channels: ["CH1"], values: [2], time: "t1" },
    ]);
  });

  it("keeps the first packet timestamp when only a partial UTF-8 character arrived", () => {
    const decoder = new PlotStreamDecoder("text");
    const payload = textBytes("温度:1,2\n");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: payload.slice(0, 1) })).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: payload.slice(1) })
    ).toEqual([{ channels: ["温度1", "温度2"], values: [1, 2], time: "t1" }]);
  });

  it("does not strip printable bytes that are part of a JustFloat payload", () => {
    const payload = [0x41, 0x42, 0x43, 0x44, ...justFloatBytes([2])];
    const frames = extractPlotFrames(payload, "auto");
    expect(frames).toHaveLength(1);
    expect(frames[0].channels).toEqual(["CH1", "CH2"]);
    expect(frames[0].values[0]).toBeCloseTo(781.0352, 3);
    expect(frames[0].values[1]).toBe(2);
  });

  it("treats a newline inside a printable JustFloat payload as frame data", () => {
    const payload = [0x41, 0x42, 0x43, 0x0a, 0x00, 0x00, 0x80, 0x7f];
    const expected = new DataView(new Uint8Array(payload.slice(0, 4)).buffer).getFloat32(0, true);
    const frames = extractPlotFrames(payload, "auto");
    expect(frames).toHaveLength(1);
    expect(frames[0].channels).toEqual(["CH1"]);
    expect(frames[0].values[0]).toBe(expected);

    const decoder = new PlotStreamDecoder("auto");
    const decoded = decoder.append({ id: 1, time: "t1", tx: false, bytes: payload });
    expect(decoded).toHaveLength(1);
    expect(decoded[0].time).toBe("t1");
    expect(decoded[0].values[0]).toBe(expected);
  });

  it("waits instead of guessing channels for ambiguous leading zero padding", () => {
    expect(extractPlotFrames([0, 0, 0, 0, 0, ...justFloatBytes([1])], "auto")).toEqual([]);
    expect(extractPlotFrames([0, 0, 0, 0, 0, 0, 0, 0, ...justFloatBytes([1])], "auto")).toEqual(
      []
    );

    const decoder = new PlotStreamDecoder("auto");
    expect(
      decoder.append({
        id: 1,
        time: "t1",
        tx: false,
        bytes: [0, 0, 0, 0, 0, ...justFloatBytes([1])],
      })
    ).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: justFloatBytes([2]) })
    ).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
      { channels: ["CH1"], values: [2], time: "t2" },
    ]);
  });


  it("resynchronizes after a non-printable byte before JustFloat", () => {
    const payload = [0x00, ...justFloatBytes([1])];
    expect(extractPlotFrames(payload, "auto")).toEqual([
      { channels: ["CH1"], values: [1] },
    ]);

    const decoder = new PlotStreamDecoder("auto");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: payload })).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
    ]);
  });

  it("resynchronizes multi-channel JustFloat after leading zeros or non-printable noise", () => {
    const f1 = justFloatBytes([1.5, -2.25]);
    const f2 = justFloatBytes([3.0, 4.5]);

    // 4 leading zero bytes before 2-channel frames must not be absorbed as CH1=0
    expect(extractPlotFrames([0, 0, 0, 0, ...f1, ...f2], "auto")).toEqual([
      { channels: ["CH1", "CH2"], values: [1.5, -2.25] },
      { channels: ["CH1", "CH2"], values: [3.0, 4.5] },
    ]);

    const zeroDecoder = new PlotStreamDecoder("auto");
    expect(
      zeroDecoder.append({ id: 1, time: "t1", tx: false, bytes: [0, 0, 0, 0, ...f1] })
    ).toEqual([]);
    expect(
      zeroDecoder.append({ id: 2, time: "t2", tx: false, bytes: f2 })
    ).toEqual([
      { channels: ["CH1", "CH2"], values: [1.5, -2.25], time: "t1" },
      { channels: ["CH1", "CH2"], values: [3.0, 4.5], time: "t2" },
    ]);

    // Single non-printable byte before 2-channel frames
    expect(extractPlotFrames([0xff, ...f1, ...f2], "auto")).toEqual([
      { channels: ["CH1", "CH2"], values: [1.5, -2.25] },
      { channels: ["CH1", "CH2"], values: [3.0, 4.5] },
    ]);

    // Truncated first frame (only 2 bytes before first tail) recovers cleanly on frame 2
    expect(extractPlotFrames([0xaa, 0xbb, 0x00, 0x00, 0x80, 0x7f, ...f1, ...f2], "auto")).toEqual([
      { channels: ["CH1", "CH2"], values: [1.5, -2.25] },
      { channels: ["CH1", "CH2"], values: [3.0, 4.5] },
    ]);
  });

  it("keeps the current packet timestamp for a partial UTF-8 line after a complete line", () => {
    const decoder = new PlotStreamDecoder("text");
    const textPayload = textBytes("温度:1,2\n");
    expect(
      decoder.append({
        id: 1,
        time: "t1",
        tx: false,
        bytes: [...textBytes("1\n"), textPayload[0]],
      })
    ).toEqual([{ channels: ["CH1"], values: [1], time: "t1" }]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: textPayload.slice(1) })
    ).toEqual([{ channels: ["温度1", "温度2"], values: [1, 2], time: "t1" }]);
  });

  it("keeps probing after a printable startup banner and then locks JustFloat", () => {
    const decoder = new PlotStreamDecoder("auto");
    expect(
      decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("READY\n") })
    ).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: justFloatBytes([7.5]) })
    ).toEqual([{ channels: ["CH1"], values: [7.5], time: "t2" }]);
  });

  it("preserves packet segment times when auto mode locks to text", () => {
    const decoder = new PlotStreamDecoder("auto");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("1") })).toEqual([]);
    expect(
      decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("0\n2\n") })
    ).toEqual([
      { channels: ["CH1"], values: [10], time: "t1" },
      { channels: ["CH1"], values: [2], time: "t2" },
    ]);
  });

  it("parses multiple text lines from one packet and retains a partial tail", () => {
    const decoder = new PlotStreamDecoder("text");
    expect(decoder.append({ id: 1, time: "t1", tx: false, bytes: textBytes("1\n2\n3") })).toEqual([
      { channels: ["CH1"], values: [1], time: "t1" },
      { channels: ["CH1"], values: [2], time: "t1" },
    ]);
    expect(decoder.append({ id: 2, time: "t2", tx: false, bytes: textBytes("\n") })).toEqual([
      { channels: ["CH1"], values: [3], time: "t1" },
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

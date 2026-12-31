import { describe, expect, it } from "vitest";
import {
  computeCrc16Ccitt,
  computeCrc16Modbus,
  computeCrc32,
  computeCrc8Maxim,
  computeLrc,
  computeSum8,
  computeXor8,
  decodeBytes,
  filterPackets,
  formatAsciiPreview,
  formatPacketText,
  inspectBytes,
  updateFilteredPackets,
} from "./format";
import type { Packet } from "../types/serial";

const standardVector = Array.from(new TextEncoder().encode("123456789"));

describe("format and checksum helpers", () => {
  it("formats text, hex, ascii and decimal views", () => {
    const bytes = [0x41, 0x0d, 0x0a, 0x00, 0xff];
    expect(decodeBytes(bytes, "utf-8")).toBe("A\\r\\n\\0\uFFFD");
    expect(formatAsciiPreview(bytes)).toBe("A....");
    expect(formatPacketText(bytes, "H")).toBe("41 0D 0A 00 FF");
    expect(formatPacketText(bytes, "S")).toBe("41 0D 0A 00 FF  |  A....");
    expect(formatPacketText(bytes, "D")).toBe("65 13 10 0 255");
  });

  it("matches the standard checksum vectors", () => {
    expect(computeXor8(standardVector)).toBe(0x31);
    expect(computeSum8(standardVector)).toBe(0xDD);
    expect(computeLrc(standardVector)).toBe(0x23);
    expect(computeCrc8Maxim(standardVector)).toBe(0xA1);
    expect(computeCrc16Modbus(standardVector)).toBe(0x4B37);
    expect(computeCrc16Ccitt(standardVector)).toBe(0x31C3);
    expect(computeCrc32(standardVector)).toBe(0xCBF43926);
  });

  it("filters by direction, rendered data and timestamp", () => {
    const packets: Packet[] = [
      { id: 1, time: "10:00:00.001", tx: false, bytes: [0x41, 0x42] },
      { id: 2, time: "10:00:00.002", tx: true, bytes: [0x43, 0x44] },
    ];

    expect(filterPackets(packets, "all", "", "H", "utf-8")).toBe(packets);
    expect(filterPackets(packets, "rx", "", "H", "utf-8").map((p) => p.id)).toEqual([1]);
    expect(filterPackets(packets, "tx", "", "H", "utf-8").map((p) => p.id)).toEqual([2]);
    expect(filterPackets(packets, "all", "41", "H", "utf-8").map((p) => p.id)).toEqual([1]);
    expect(filterPackets(packets, "all", "00.002", "H", "utf-8").map((p) => p.id)).toEqual([2]);
  });

  it("updates filtered rows incrementally without duplicated or expired packets", () => {
    const makePacket = (id: number, tx = false): Packet => ({
      id,
      time: `10:00:00.${String(id).padStart(3, "0")}`,
      tx,
      bytes: [id & 0xff],
    });
    const initial = Array.from({ length: 100 }, (_, index) => makePacket(index + 1, index % 3 === 0));
    let cache = updateFilteredPackets(null, initial, {
      key: "session-a|all|",
      direction: "all",
      searchQuery: "",
      viewMode: "H",
      textEncoding: "utf-8",
    });

    const live = [...initial.slice(10), makePacket(101), makePacket(102)];
    cache = updateFilteredPackets(cache, live, {
      key: "session-a|all|",
      direction: "all",
      searchQuery: "",
      viewMode: "H",
      textEncoding: "utf-8",
    });
    expect(cache.rows).toBe(live);
    expect(cache.rows.map((packet) => packet.id)).toEqual(
      filterPackets(live, "all", "", "H", "utf-8").map((packet) => packet.id)
    );

    cache = updateFilteredPackets(cache, live, {
      key: "session-a|rx|00.101",
      direction: "rx",
      searchQuery: "00.101",
      viewMode: "H",
      textEncoding: "utf-8",
    });
    expect(cache.rows.map((packet) => packet.id)).toEqual([101]);

    cache = updateFilteredPackets(cache, [], {
      key: "session-a|rx|00.101",
      direction: "rx",
      searchQuery: "00.101",
      viewMode: "H",
      textEncoding: "utf-8",
    });
    expect(cache.rows).toEqual([]);
    expect(cache.processedThroughId).toBe(0);
  });

  it("inspects numeric values using little and big endian", () => {
    const info = inspectBytes([0x01, 0x02, 0x03, 0x04]);
    expect(info.u16Le).toBe(0x0201);
    expect(info.u16Be).toBe(0x0102);
    expect(info.u32Le).toBe(0x04030201);
    expect(info.u32Be).toBe(0x01020304);
    expect(info.hex).toBe("01 02 03 04");
  });
});

import type { DirectionFilter, Packet, TextEncoding, ViewMode } from "../types/serial";

const utf8Decoder = new TextDecoder("utf-8", { fatal: false });
let gb18030Decoder: TextDecoder | null = null;

function getGbDecoder(): TextDecoder {
  if (!gb18030Decoder) {
    try {
      gb18030Decoder = new TextDecoder("gb18030", { fatal: false });
    } catch {
      gb18030Decoder = utf8Decoder;
    }
  }
  return gb18030Decoder;
}

export function decodeBytes(bytes: number[], encoding: TextEncoding): string {
  const decoder = encoding === "gb18030" ? getGbDecoder() : utf8Decoder;
  return decoder
    .decode(new Uint8Array(bytes))
    .replace(/\r/g, "\\r")
    .replace(/\n/g, "\\n")
    .replace(/\0/g, "\\0");
}

export function formatAsciiPreview(bytes: number[]): string {
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    const b = bytes[i];
    out += b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : ".";
  }
  return out;
}

export function formatPacketText(
  bytes: number[],
  mode: ViewMode,
  encoding: TextEncoding = "utf-8"
): string {
  if (mode === "H") {
    let out = "";
    for (let i = 0; i < bytes.length; i++) {
      if (i > 0) out += " ";
      out += bytes[i].toString(16).toUpperCase().padStart(2, "0");
    }
    return out;
  }
  if (mode === "S") {
    return `${formatPacketText(bytes, "H")}  |  ${formatAsciiPreview(bytes)}`;
  }
  if (mode === "D") {
    return bytes.join(" ");
  }
  return decodeBytes(bytes, encoding);
}

function packetMatchesFilter(
  packet: Packet,
  direction: DirectionFilter,
  query: string,
  viewMode: ViewMode,
  textEncoding: TextEncoding
): boolean {
  if (direction === "rx" && packet.tx) return false;
  if (direction === "tx" && !packet.tx) return false;
  if (!query) return true;
  const text = formatPacketText(packet.bytes, viewMode, textEncoding).toLowerCase();
  return text.includes(query) || packet.time.toLowerCase().includes(query);
}

export function filterPackets(
  packets: Packet[],
  direction: DirectionFilter,
  searchQuery: string,
  viewMode: ViewMode,
  textEncoding: TextEncoding
): Packet[] {
  const query = searchQuery.trim().toLowerCase();
  if (direction === "all" && !query) return packets;
  return packets.filter((packet) =>
    packetMatchesFilter(packet, direction, query, viewMode, textEncoding)
  );
}

export interface PacketFilterCache {
  key: string;
  rows: Packet[];
  processedThroughId: number;
}

export function updateFilteredPackets(
  previous: PacketFilterCache | null,
  packets: Packet[],
  options: {
    key: string;
    direction: DirectionFilter;
    searchQuery: string;
    viewMode: ViewMode;
    textEncoding: TextEncoding;
  }
): PacketFilterCache {
  const query = options.searchQuery.trim().toLowerCase();
  if (options.direction === "all" && !query) {
    const latestId = packets.length > 0 ? packets[packets.length - 1].id : 0;
    if (previous && previous.key === options.key && previous.rows === packets) {
      return previous;
    }
    return {
      key: options.key,
      rows: packets,
      processedThroughId: latestId,
    };
  }

  if (!previous || previous.key !== options.key) {
    return {
      key: options.key,
      rows: filterPackets(
        packets,
        options.direction,
        options.searchQuery,
        options.viewMode,
        options.textEncoding
      ),
      processedThroughId: packets.length > 0 ? packets[packets.length - 1].id : 0,
    };
  }

  if (packets.length === 0) {
    return previous.rows.length === 0
      ? previous
      : { key: options.key, rows: [], processedThroughId: 0 };
  }

  const firstSourceId = packets[0].id;
  const latestId = packets[packets.length - 1].id;
  if (latestId < previous.processedThroughId) {
    return {
      key: options.key,
      rows: filterPackets(
        packets,
        options.direction,
        options.searchQuery,
        options.viewMode,
        options.textEncoding
      ),
      processedThroughId: latestId,
    };
  }

  let firstRetained = 0;
  while (
    firstRetained < previous.rows.length &&
    previous.rows[firstRetained].id < firstSourceId
  ) {
    firstRetained += 1;
  }
  const rows =
    firstRetained === 0 ? [...previous.rows] : previous.rows.slice(firstRetained);

  let start = packets.length;
  while (start > 0 && packets[start - 1].id > previous.processedThroughId) {
    start -= 1;
  }
  for (let i = start; i < packets.length; i++) {
    const packet = packets[i];
    if (
      packet.id > previous.processedThroughId &&
      packetMatchesFilter(
        packet,
        options.direction,
        query,
        options.viewMode,
        options.textEncoding
      )
    ) {
      rows.push(packet);
    }
  }

  return {
    key: options.key,
    rows,
    processedThroughId: Math.max(previous.processedThroughId, latestId),
  };
}

export function formatBytes(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)} MB`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)} KB`;
  return `${n} B`;
}

export function formatRate(bytesPerSec: number): string {
  if (bytesPerSec >= 1_000_000) return `${(bytesPerSec / 1_000_000).toFixed(2)} MB/s`;
  if (bytesPerSec >= 1_000) return `${(bytesPerSec / 1_000).toFixed(1)} KB/s`;
  return `${bytesPerSec} B/s`;
}

export function lineLabel(v: boolean | null): string {
  if (v === true) return "HIGH";
  if (v === false) return "LOW";
  return "—";
}

export function buildTimestampFilename(prefix: string, ext: string): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
  return `${prefix}-${stamp}.${ext}`;
}

export function computeXor8(bytes: number[]): number {
  let acc = 0;
  for (const b of bytes) acc ^= b;
  return acc & 0xff;
}

export function computeSum8(bytes: number[]): number {
  let sum = 0;
  for (const b of bytes) sum = (sum + b) & 0xff;
  return sum;
}

export function computeLrc(bytes: number[]): number {
  return ((~computeSum8(bytes) + 1) & 0xff) >>> 0;
}

export function computeCrc8Maxim(bytes: number[]): number {
  let crc = 0;
  for (const b of bytes) {
    crc ^= b & 0xff;
    for (let i = 0; i < 8; i++) {
      crc = (crc & 1) !== 0 ? (crc >>> 1) ^ 0x8c : crc >>> 1;
    }
  }
  return crc & 0xff;
}

export function computeCrc16Modbus(bytes: number[]): number {
  let crc = 0xffff;
  for (const b of bytes) {
    crc ^= b;
    for (let i = 0; i < 8; i++) {
      crc = (crc & 1) !== 0 ? (crc >>> 1) ^ 0xa001 : crc >>> 1;
    }
  }
  return crc & 0xffff;
}

export function computeCrc16Ccitt(bytes: number[]): number {
  let crc = 0x0000;
  for (const b of bytes) {
    crc ^= (b & 0xff) << 8;
    for (let i = 0; i < 8; i++) {
      crc = (crc & 0x8000) !== 0 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
    }
  }
  return crc & 0xffff;
}

export function computeCrc32(bytes: number[]): number {
  let crc = 0xffffffff;
  for (const b of bytes) {
    crc ^= b & 0xff;
    for (let i = 0; i < 8; i++) {
      crc = (crc & 1) !== 0 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
    }
  }
  return (~crc) >>> 0;
}

export interface ByteInspection {
  length: number;
  utf8: string;
  gb18030: string;
  hex: string;
  dec: string;
  xor8: string;
  sum8: string;
  lrc: string;
  crc8Maxim: string;
  crc16Le: string;
  crc16Ccitt: string;
  crc32: string;
  u16Le: number | null;
  u16Be: number | null;
  i16Le: number | null;
  u32Le: number | null;
  u32Be: number | null;
  f32Le: number | null;
  f32Be: number | null;
}

export function inspectBytes(bytes: number[]): ByteInspection {
  const arr = new Uint8Array(bytes);
  const view = new DataView(arr.buffer, arr.byteOffset, arr.byteLength);
  const crc = computeCrc16Modbus(bytes);
  const crcLo = (crc & 0xff).toString(16).toUpperCase().padStart(2, "0");
  const crcHi = ((crc >>> 8) & 0xff).toString(16).toUpperCase().padStart(2, "0");
  const ccitt = computeCrc16Ccitt(bytes);
  const crc32 = computeCrc32(bytes);

  return {
    length: bytes.length,
    utf8: formatPacketText(bytes, "T", "utf-8"),
    gb18030: formatPacketText(bytes, "T", "gb18030"),
    hex: formatPacketText(bytes, "H"),
    dec: formatPacketText(bytes, "D"),
    xor8: `0x${computeXor8(bytes).toString(16).toUpperCase().padStart(2, "0")}`,
    sum8: `0x${computeSum8(bytes).toString(16).toUpperCase().padStart(2, "0")}`,
    lrc: `0x${computeLrc(bytes).toString(16).toUpperCase().padStart(2, "0")}`,
    crc8Maxim: `0x${computeCrc8Maxim(bytes).toString(16).toUpperCase().padStart(2, "0")}`,
    crc16Le: `${crcLo} ${crcHi} (0x${crc.toString(16).toUpperCase().padStart(4, "0")})`,
    crc16Ccitt: `0x${ccitt.toString(16).toUpperCase().padStart(4, "0")}`,
    crc32: `0x${crc32.toString(16).toUpperCase().padStart(8, "0")}`,
    u16Le: bytes.length >= 2 ? view.getUint16(0, true) : null,
    u16Be: bytes.length >= 2 ? view.getUint16(0, false) : null,
    i16Le: bytes.length >= 2 ? view.getInt16(0, true) : null,
    u32Le: bytes.length >= 4 ? view.getUint32(0, true) : null,
    u32Be: bytes.length >= 4 ? view.getUint32(0, false) : null,
    f32Le: bytes.length >= 4 ? view.getFloat32(0, true) : null,
    f32Be: bytes.length >= 4 ? view.getFloat32(0, false) : null,
  };
}

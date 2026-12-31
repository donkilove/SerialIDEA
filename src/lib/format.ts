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

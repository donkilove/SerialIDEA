import { useMemo } from "react";
import { Copy, Minus } from "lucide-react";
import { inspectBytes } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

export function InspectorPanel() {
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);
  const showToast = useWorkbenchStore((s) => s.showToast);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const rows = session.frozenPackets ?? session.packets;
  const packet = useMemo(
    () => rows.find((p) => p.id === session.selectedPacketId) ?? rows[rows.length - 1] ?? null,
    [rows, session.selectedPacketId]
  );

  const info = useMemo(
    () => (packet ? inspectBytes(packet.bytes) : null),
    [packet]
  );

  const copyText = (label: string, text: string) => {
    void navigator.clipboard.writeText(text).then(() => {
      showToast(`已复制 ${label}`, "success");
    });
  };

  return (
    <div className="h-full flex flex-col bg-[#1e1f22] rounded-[8px] border border-[#2b2d30] overflow-hidden">
      <div className="h-[34px] shrink-0 px-3 flex items-center justify-between border-b border-[#2b2d30]">
        <span className="text-[12px] font-medium text-[#dfe1e5]">帧字节检查器</span>
        <button
          type="button"
          onClick={() => toggleRightPanel("inspector")}
          title="收起检查器"
          className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
        >
          <Minus className="w-3.5 h-3.5" />
        </button>
      </div>

      {!packet || !info ? (
        <div className="flex-1 flex items-center justify-center p-4 text-center text-[11px] text-[#868a91]">
          点击终端里的任意一行数据帧，即可实时查看多进制、校验和与数值解码。
        </div>
      ) : (
        <div className="flex-1 overflow-y-auto p-3 space-y-3 text-[11px]">
          <div className="flex items-center justify-between text-[#9da0a8] font-mono-ide">
            <span className={packet.tx ? "text-[#cf8e6d]" : "text-[#6b9bfa]"}>
              {packet.tx ? "TX 发送帧" : "RX 接收帧"}
            </span>
            <span>
              {packet.time} · {info.length} B
            </span>
          </div>

          {(
            [
              ["HEX", info.hex],
              ["UTF-8", info.utf8],
              ["DEC", info.dec],
            ] as const
          ).map(([label, val]) => (
            <div key={label} className="space-y-1">
              <div className="flex items-center justify-between text-[#868a91]">
                <span>{label}</span>
                <button
                  type="button"
                  onClick={() => copyText(label, val)}
                  className="p-0.5 rounded hover:bg-[#2b2d30] hover:text-white cursor-pointer"
                  title={`复制 ${label}`}
                >
                  <Copy className="w-3 h-3" />
                </button>
              </div>
              <div className="p-2 rounded-[5px] bg-[#18181a] border border-[#2b2d30] font-mono-ide text-[11px] text-[#dfe1e5] break-all max-h-[84px] overflow-y-auto select-text">
                {val}
              </div>
            </div>
          ))}

          {/* Checksums */}
          <div className="pt-2 border-t border-[#2b2d30] space-y-1">
            <div className="text-[#868a91] mb-1">校验计算</div>
            <Row label="XOR-8" value={info.xor8} />
            <Row label="SUM-8" value={info.sum8} />
            <Row label="CRC-16/MODBUS" value={info.crc16Le} />
          </div>

          {/* Numeric decoding */}
          <div className="pt-2 border-t border-[#2b2d30] space-y-1">
            <div className="text-[#868a91] mb-1">首字节数值解码</div>
            <Row label="uint16 (LE / BE)" value={info.u16Le !== null ? `${info.u16Le} / ${info.u16Be}` : "—"} />
            <Row label="int16 (LE)" value={info.i16Le !== null ? String(info.i16Le) : "—"} />
            <Row label="uint32 (LE / BE)" value={info.u32Le !== null ? `${info.u32Le} / ${info.u32Be}` : "—"} />
            <Row
              label="float32 (LE)"
              value={info.f32Le !== null ? info.f32Le.toPrecision(6) : "—"}
            />
            <Row
              label="float32 (BE)"
              value={info.f32Be !== null ? info.f32Be.toPrecision(6) : "—"}
            />
          </div>
        </div>
      )}
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2 py-0.5 font-mono-ide">
      <span className="text-[#868a91] font-sans">{label}</span>
      <span className="text-[#dfe1e5] select-text truncate">{value}</span>
    </div>
  );
}

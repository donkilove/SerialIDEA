import { useEffect, useState } from "react";
import { Copy, Minus } from "lucide-react";
import { inspectBytes } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
import type { ByteInspection } from "../types/serial";

export function InspectorPanel() {
  const { packet } = useActiveSession((s) => {
    const rows = s.frozenPackets ?? s.packets;
    return {
      packet:
        rows.find((candidate) => candidate.id === s.selectedPacketId) ??
        rows[rows.length - 1] ??
        null,
    };
  });
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);
  const showToast = useWorkbenchStore((s) => s.showToast);

  const [info, setInfo] = useState<ByteInspection | null>(null);

  useEffect(() => {
    if (!packet) {
      setInfo(null);
      return;
    }
    let cancelled = false;
    void inspectBytes(packet.bytes)
      .then((result) => {
        if (!cancelled) setInfo(result);
      })
      .catch(() => {
        if (!cancelled) setInfo(null);
      });
    return () => {
      cancelled = true;
    };
  }, [packet]);

  const copyText = (label: string, text: string) => {
    void navigator.clipboard.writeText(text).then(() => {
      showToast(`已复制 ${label}`, "success");
    });
  };

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <span className="text-[13px] font-semibold text-[#f0f2f6]">帧字节检查器</span>
        <button
          type="button"
          onClick={() => toggleRightPanel("inspector")}
          title="收起检查器"
          className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
        >
          <Minus className="w-4 h-4" />
        </button>
      </div>

      {!packet || !info ? (
        <div className="flex-1 flex items-center justify-center p-5 text-center text-[12.5px] text-[#aeb4c0] leading-relaxed">
          点击终端里的任意一行数据帧，即可实时查看多进制、校验和与数值解码。
        </div>
      ) : (
        <div className="flex-1 overflow-y-auto p-3.5 space-y-3.5 text-[12.5px]">
          <div className="flex items-center justify-between text-[#c5cad4] font-mono-ide">
            <span className={packet.tx ? "text-[#f5b971] font-semibold" : "text-[#7cc0ff] font-semibold"}>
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
              ["GBK / GB18030", info.gb18030],
              ["DEC", info.dec],
            ] as const
          ).map(([label, val]) => (
            <div key={label} className="space-y-1.5">
              <div className="flex items-center justify-between text-[#b4bac6] text-[12px]">
                <span className="font-medium">{label}</span>
                <button
                  type="button"
                  onClick={() => copyText(label, val)}
                  className="p-1 rounded hover:bg-[#343844] hover:text-white cursor-pointer"
                  title={`复制 ${label}`}
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
              </div>
              <div className="p-2.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46] font-mono-ide text-[12.5px] text-[#f0f2f6] break-all max-h-[96px] overflow-y-auto select-text">
                {val}
              </div>
            </div>
          ))}

          {/* Checksums */}
          <div className="pt-3 border-t border-[#383c46] space-y-1.5">
            <div className="text-[12px] font-medium text-[#b4bac6] mb-1">校验计算</div>
            <Row label="XOR-8" value={info.xor8} />
            <Row label="SUM-8" value={info.sum8} />
            <Row label="LRC" value={info.lrc} />
            <Row label="CRC-8/MAXIM" value={info.crc8Maxim} />
            <Row label="CRC-16/MODBUS" value={info.crc16Le} />
            <Row label="CRC-16/CCITT" value={info.crc16Ccitt} />
            <Row label="CRC-32" value={info.crc32} />
          </div>

          {/* Numeric decoding */}
          <div className="pt-3 border-t border-[#383c46] space-y-1.5">
            <div className="text-[12px] font-medium text-[#b4bac6] mb-1">首字节数值解码</div>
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
    <div className="flex items-center justify-between gap-2 py-0.5 font-mono-ide text-[12.5px]">
      <span className="text-[#aeb4c0] font-sans">{label}</span>
      <span className="text-[#f0f2f6] select-text truncate">{value}</span>
    </div>
  );
}

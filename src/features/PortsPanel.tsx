import {
  Cable,
  Lock,
  Minus,
  Play,
  RefreshCw,
  Square,
  Usb,
} from "lucide-react";
import { lineLabel } from "../lib/format";
import { useWorkbenchStore } from "../store/useWorkbenchStore";
import type { FlowMode, ParityMode } from "../types/serial";

const COMMON_BAUDS = [
  "9600",
  "19200",
  "38400",
  "57600",
  "115200",
  "230400",
  "460800",
  "921600",
];

export function PortsPanel() {
  const ports = useWorkbenchStore((s) => s.ports);
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const refreshPorts = useWorkbenchStore((s) => s.refreshPorts);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const toggleConnect = useWorkbenchStore((s) => s.toggleConnect);
  const setLine = useWorkbenchStore((s) => s.setLine);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const connected = session.status === "connected";
  const opening = session.status === "opening";
  const locked = connected || opening;

  return (
    <div className="h-full flex flex-col bg-[#1e1f22] rounded-[8px] border border-[#2b2d30] overflow-hidden">
      {/* Tool window header (mirrors OpenIDEA "项目" header) */}
      <div className="h-[34px] shrink-0 px-3 flex items-center justify-between border-b border-[#2b2d30]">
        <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#dfe1e5]">
          <span>串口与参数</span>
          {locked && (
            <span className="inline-flex items-center gap-0.5 text-[10px] px-1.5 py-0.5 rounded bg-[#25262b] text-[#868a91]">
              <Lock className="w-2.5 h-2.5" />
              已锁定
            </span>
          )}
        </div>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => void refreshPorts()}
            title="刷新串口列表"
            className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("ports")}
            title="收起面板"
            className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Scrollable content */}
      <div className="flex-1 overflow-y-auto px-2.5 py-2.5 space-y-4">
        {/* Detected hardware ports */}
        <section>
          <div className="px-1 mb-1.5 flex items-center justify-between text-[11px] text-[#868a91]">
            <span>已发现设备</span>
            <span className="font-mono-ide text-[10px]">{ports.length}</span>
          </div>

          {ports.length === 0 ? (
            <div className="px-2.5 py-3 rounded-[6px] bg-[#18181a] border border-[#2b2d30] text-[11px] text-[#868a91] leading-relaxed">
              未检测到可用串口，接入硬件后每 2 秒自动刷新。
            </div>
          ) : (
            <div className="space-y-0.5">
              {ports.map((p) => {
                const active = p.name === session.port;
                const isThisConnected = active && connected;
                return (
                  <button
                    key={p.name}
                    type="button"
                    disabled={locked && !active}
                    onClick={() => {
                      if (!locked) {
                        updateSession(session.id, { port: p.name, error: null }, true);
                      }
                    }}
                    onDoubleClick={() => {
                      if (!locked) {
                        updateSession(session.id, { port: p.name, error: null }, true);
                        void toggleConnect(session.id);
                      }
                    }}
                    className={`w-full px-2 py-1.5 rounded-[5px] flex items-center gap-2 text-left transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
                      active
                        ? "bg-[#2e436e]/65 text-white"
                        : "text-[#bcbec4] hover:bg-[#27282d]"
                    }`}
                  >
                    <Usb
                      className={`w-3.5 h-3.5 shrink-0 ${
                        isThisConnected
                          ? "text-[#6aab73]"
                          : active
                            ? "text-[#6b9bfa]"
                            : "text-[#868a91]"
                      }`}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-1">
                        <span className="font-mono-ide text-[12px] font-medium truncate">
                          {p.name}
                        </span>
                        {isThisConnected && (
                          <span className="text-[10px] text-[#6aab73] shrink-0">
                            ONLINE
                          </span>
                        )}
                      </div>
                      <div className="text-[10px] text-[#868a91] truncate">
                        {p.description}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </section>

        {/* Serial Parameters */}
        <section className="space-y-2.5 pt-2 border-t border-[#2b2d30]">
          <div className="px-1 text-[11px] text-[#868a91]">通信参数</div>

          {/* Baud rate */}
          <div className="space-y-1">
            <label className="block px-1 text-[11px] text-[#9da0a8]">波特率</label>
            <div className="flex gap-1">
              <input
                type="text"
                disabled={locked}
                value={session.baud}
                onChange={(e) =>
                  updateSession(session.id, { baud: e.target.value }, false)
                }
                onBlur={() => updateSession(session.id, {}, true)}
                placeholder="115200"
                className="flex-1 min-w-0 h-[27px] px-2 rounded-[5px] bg-[#18181a] border border-[#32343a] focus:border-[#3574f0] focus:outline-none font-mono-ide text-[12px] text-[#dfe1e5] disabled:opacity-55"
              />
              <select
                disabled={locked}
                value={COMMON_BAUDS.includes(session.baud) ? session.baud : ""}
                onChange={(e) => {
                  if (e.target.value) {
                    updateSession(session.id, { baud: e.target.value }, true);
                  }
                }}
                aria-label="常用波特率"
                className="w-[74px] h-[27px] px-1 rounded-[5px] bg-[#25262b] border border-[#32343a] text-[11px] text-[#bcbec4] focus:border-[#3574f0] focus:outline-none disabled:opacity-55 cursor-pointer"
              >
                <option value="" disabled>
                  常用
                </option>
                {COMMON_BAUDS.map((b) => (
                  <option key={b} value={b} className="bg-[#25262b]">
                    {b}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {/* Data bits + Stop bits */}
          <div className="grid grid-cols-2 gap-2">
            <div className="space-y-1">
              <span className="block px-1 text-[11px] text-[#9da0a8]">数据位</span>
              <div className="grid grid-cols-4 gap-0.5 p-0.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30]">
                {(["5", "6", "7", "8"] as const).map((b) => (
                  <button
                    key={b}
                    type="button"
                    disabled={locked}
                    onClick={() => updateSession(session.id, { bits: b }, true)}
                    className={`h-[22px] rounded-[4px] font-mono-ide text-[11px] transition-colors cursor-pointer disabled:cursor-not-allowed ${
                      session.bits === b
                        ? "bg-[#2e436e] text-white"
                        : "text-[#868a91] hover:text-[#dfe1e5]"
                    }`}
                  >
                    {b}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-1">
              <span className="block px-1 text-[11px] text-[#9da0a8]">停止位</span>
              <div className="grid grid-cols-2 gap-0.5 p-0.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30]">
                {(["1", "2"] as const).map((st) => (
                  <button
                    key={st}
                    type="button"
                    disabled={locked}
                    onClick={() => updateSession(session.id, { stop: st }, true)}
                    className={`h-[22px] rounded-[4px] font-mono-ide text-[11px] transition-colors cursor-pointer disabled:cursor-not-allowed ${
                      session.stop === st
                        ? "bg-[#2e436e] text-white"
                        : "text-[#868a91] hover:text-[#dfe1e5]"
                    }`}
                  >
                    {st}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Parity */}
          <div className="space-y-1">
            <span className="block px-1 text-[11px] text-[#9da0a8]">校验位</span>
            <div className="grid grid-cols-3 gap-0.5 p-0.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30]">
              {(
                [
                  ["None", "N"],
                  ["Odd", "O"],
                  ["Even", "E"],
                ] as [string, ParityMode][]
              ).map(([label, val]) => (
                <button
                  key={val}
                  type="button"
                  disabled={locked}
                  onClick={() => updateSession(session.id, { parity: val }, true)}
                  className={`h-[22px] rounded-[4px] text-[11px] transition-colors cursor-pointer disabled:cursor-not-allowed ${
                    session.parity === val
                      ? "bg-[#2e436e] text-white"
                      : "text-[#868a91] hover:text-[#dfe1e5]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {/* Flow control */}
          <div className="space-y-1">
            <span className="block px-1 text-[11px] text-[#9da0a8]">流控</span>
            <div className="grid grid-cols-3 gap-0.5 p-0.5 rounded-[5px] bg-[#18181a] border border-[#2b2d30]">
              {(
                [
                  ["无", "N"],
                  ["RTS/CTS", "H"],
                  ["XON/OFF", "S"],
                ] as [string, FlowMode][]
              ).map(([label, val]) => (
                <button
                  key={val}
                  type="button"
                  disabled={locked}
                  onClick={() => updateSession(session.id, { flow: val }, true)}
                  className={`h-[22px] rounded-[4px] text-[11px] transition-colors cursor-pointer disabled:cursor-not-allowed ${
                    session.flow === val
                      ? "bg-[#2e436e] text-white"
                      : "text-[#868a91] hover:text-[#dfe1e5]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </section>

        {/* Modem Control Lines */}
        <section className="space-y-2 pt-2 border-t border-[#2b2d30]">
          <div className="px-1 text-[11px] text-[#868a91]">调制解调器线路</div>
          <div className="grid grid-cols-2 gap-1.5">
            {(
              [
                ["DTR", session.dtr],
                ["RTS", session.rts],
              ] as const
            ).map(([name, active]) => (
              <button
                key={name}
                type="button"
                disabled={!connected}
                onClick={() => void setLine(session.id, name, !active)}
                className={`h-[26px] rounded-[5px] px-2 flex items-center justify-between text-[11px] font-mono-ide border transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
                  active
                    ? "bg-[#243829] border-[#32523a] text-[#6aab73]"
                    : "bg-[#18181a] border-[#2b2d30] text-[#868a91] hover:text-[#dfe1e5]"
                }`}
              >
                <span>{name}</span>
                <span className="text-[10px]">{active ? "ON" : "OFF"}</span>
              </button>
            ))}
          </div>

          <div className="grid grid-cols-4 gap-1 pt-0.5">
            {(
              [
                ["CTS", session.lines.cts],
                ["DSR", session.lines.dsr],
                ["RI", session.lines.ri],
                ["CD", session.lines.cd],
              ] as const
            ).map(([label, state]) => (
              <div
                key={label}
                className="px-1.5 py-1 rounded-[4px] bg-[#18181a] border border-[#2b2d30] text-center"
              >
                <div className="text-[9px] text-[#6f737a] font-mono-ide">{label}</div>
                <div
                  className={`text-[10px] font-mono-ide ${
                    state === true
                      ? "text-[#6aab73]"
                      : state === false
                        ? "text-[#868a91]"
                        : "text-[#5a5d64]"
                  }`}
                >
                  {lineLabel(state)}
                </div>
              </div>
            ))}
          </div>
        </section>
      </div>

      {/* Bottom Error + Primary Connect Action */}
      <div className="shrink-0 p-2.5 border-t border-[#2b2d30] space-y-2 bg-[#1b1c1f]">
        {session.error && (
          <div className="px-2.5 py-1.5 rounded-[5px] bg-[#362225] border border-[#5c3036] text-[#f78a94] text-[11px] leading-snug break-all">
            {session.error}
          </div>
        )}
        <button
          type="button"
          onClick={() => void toggleConnect(session.id)}
          disabled={!session.port && !connected && !opening}
          className={`w-full h-[30px] rounded-[6px] flex items-center justify-center gap-1.5 text-[12px] font-medium transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
            connected || opening
              ? "bg-[#3c2427] text-[#f75464] hover:bg-[#4c2b2f] border border-[#5c3036]"
              : "bg-[#3574f0] text-white hover:bg-[#4682f5]"
          }`}
        >
          {connected || opening ? (
            <>
              <Square className="w-3.5 h-3.5 fill-current" />
              <span>{opening ? "取消连接" : "断开串口"}</span>
            </>
          ) : (
            <>
              {session.port ? (
                <Play className="w-3.5 h-3.5 fill-current" />
              ) : (
                <Cable className="w-3.5 h-3.5" />
              )}
              <span>{session.port ? `连接 ${session.port}` : "无可用串口"}</span>
            </>
          )}
        </button>
      </div>
    </div>
  );
}

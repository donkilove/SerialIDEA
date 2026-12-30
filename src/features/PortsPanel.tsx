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
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";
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
  const session = useActiveSession((s) => ({
    id: s.id,
    status: s.status,
    port: s.port,
    baud: s.baud,
    bits: s.bits,
    stop: s.stop,
    parity: s.parity,
    flow: s.flow,
    dtr: s.dtr,
    rts: s.rts,
    lines: s.lines,
    autoReconnect: s.autoReconnect,
    error: s.error,
  }));
  const refreshPorts = useWorkbenchStore((s) => s.refreshPorts);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const toggleConnect = useWorkbenchStore((s) => s.toggleConnect);
  const setLine = useWorkbenchStore((s) => s.setLine);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const connected = session.status === "connected";
  const opening = session.status === "opening";
  const reconnecting = session.status === "reconnecting";
  const locked = connected || opening || reconnecting;

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      {/* Tool window header */}
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <div className="flex items-center gap-2 text-[13px] font-semibold text-[#f0f2f6]">
          <span>串口与参数</span>
          {locked && (
            <span className="inline-flex items-center gap-1 text-[11px] font-normal px-1.5 py-0.5 rounded bg-[#2f333d] text-[#c5cad4] border border-[#434856]">
              <Lock className="w-3 h-3" />
              已锁定
            </span>
          )}
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => void refreshPorts()}
            title="刷新串口列表"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <RefreshCw className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("ports")}
            title="收起面板"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Minus className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Scrollable content */}
      <div className="flex-1 overflow-y-auto px-3 py-3 space-y-4">
        {/* Detected hardware ports */}
        <section>
          <div className="px-1 mb-2 flex items-center justify-between text-[12px] font-medium text-[#b4bac6]">
            <span>已发现设备</span>
            <span className="font-mono-ide text-[11.5px] text-[#9aa1ae]">{ports.length}</span>
          </div>

          {ports.length === 0 ? (
            <div className="px-3 py-3 rounded-[6px] bg-[#1b1d22] border border-[#383c46] text-[12px] text-[#aeb4c0] leading-relaxed">
              未检测到可用串口，接入硬件后每 2 秒自动刷新。
            </div>
          ) : (
            <div className="space-y-1">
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
                    className={`w-full px-2.5 py-2 rounded-[6px] flex items-center gap-2.5 text-left transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed border ${
                      active
                        ? "bg-[#2f4b7c]/75 border-[#496da8] text-white"
                        : "bg-[#1e2026] border-transparent text-[#d4d8e1] hover:bg-[#2d3039] hover:border-[#3e4350]"
                    }`}
                  >
                    <Usb
                      className={`w-4 h-4 shrink-0 ${
                        isThisConnected
                          ? "text-[#66e098]"
                          : active
                            ? "text-[#8ec5ff]"
                            : "text-[#aeb4c0]"
                      }`}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="font-mono-ide text-[13px] font-semibold truncate">
                          {p.name}
                        </span>
                        {isThisConnected && (
                          <span className="text-[11px] font-mono-ide text-[#66e098] shrink-0">
                            ONLINE
                          </span>
                        )}
                      </div>
                      <div
                        className={`text-[11.5px] truncate mt-0.5 ${
                          active ? "text-[#d6e4ff]" : "text-[#9aa1ae]"
                        }`}
                      >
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
        <section className="space-y-3 pt-3 border-t border-[#383c46]">
          <div className="px-1 text-[12px] font-medium text-[#b4bac6]">通信参数</div>

          {/* Baud rate */}
          <div className="space-y-1.5">
            <label className="block px-1 text-[12px] text-[#c5cad4]">波特率</label>
            <div className="flex gap-1.5">
              <input
                type="text"
                disabled={locked}
                value={session.baud}
                onChange={(e) =>
                  updateSession(session.id, { baud: e.target.value }, false)
                }
                onBlur={() => updateSession(session.id, {}, true)}
                placeholder="115200"
                className="flex-1 min-w-0 h-[32px] px-2.5 rounded-[6px] bg-[#1b1d22] border border-[#464b58] focus:border-[#5590ff] focus:outline-none font-mono-ide text-[13px] text-[#f0f2f6] disabled:opacity-55"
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
                className="w-[84px] h-[32px] px-1.5 rounded-[6px] bg-[#2c2f37] border border-[#464b58] text-[12px] font-mono-ide text-[#e2e5ec] focus:border-[#5590ff] focus:outline-none disabled:opacity-55 cursor-pointer"
              >
                <option value="" disabled>
                  常用
                </option>
                {COMMON_BAUDS.map((b) => (
                  <option key={b} value={b} className="bg-[#2a2d34]">
                    {b}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {/* Data bits + Stop bits */}
          <div className="grid grid-cols-2 gap-2">
            <div className="space-y-1.5">
              <span className="block px-1 text-[12px] text-[#c5cad4]">数据位</span>
              <div className="grid grid-cols-4 gap-0.5 p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
                {(["5", "6", "7", "8"] as const).map((b) => (
                  <button
                    key={b}
                    type="button"
                    disabled={locked}
                    onClick={() => updateSession(session.id, { bits: b }, true)}
                    className={`h-[26px] rounded-[4px] font-mono-ide text-[12px] font-medium transition-colors cursor-pointer disabled:cursor-not-allowed ${
                      session.bits === b
                        ? "bg-[#35568f] text-white"
                        : "text-[#aeb4c0] hover:text-white"
                    }`}
                  >
                    {b}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-1.5">
              <span className="block px-1 text-[12px] text-[#c5cad4]">停止位</span>
              <div className="grid grid-cols-2 gap-0.5 p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
                {(["1", "2"] as const).map((st) => (
                  <button
                    key={st}
                    type="button"
                    disabled={locked}
                    onClick={() => updateSession(session.id, { stop: st }, true)}
                    className={`h-[26px] rounded-[4px] font-mono-ide text-[12px] font-medium transition-colors cursor-pointer disabled:cursor-not-allowed ${
                      session.stop === st
                        ? "bg-[#35568f] text-white"
                        : "text-[#aeb4c0] hover:text-white"
                    }`}
                  >
                    {st}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Parity */}
          <div className="space-y-1.5">
            <span className="block px-1 text-[12px] text-[#c5cad4]">校验位</span>
            <div className="grid grid-cols-3 gap-0.5 p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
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
                  className={`h-[26px] rounded-[4px] text-[12px] font-medium transition-colors cursor-pointer disabled:cursor-not-allowed ${
                    session.parity === val
                      ? "bg-[#35568f] text-white"
                      : "text-[#aeb4c0] hover:text-white"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {/* Flow control */}
          <div className="space-y-1.5">
            <span className="block px-1 text-[12px] text-[#c5cad4]">流控</span>
            <div className="grid grid-cols-3 gap-0.5 p-0.5 rounded-[6px] bg-[#1b1d22] border border-[#383c46]">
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
                  className={`h-[26px] rounded-[4px] text-[12px] font-medium transition-colors cursor-pointer disabled:cursor-not-allowed ${
                    session.flow === val
                      ? "bg-[#35568f] text-white"
                      : "text-[#aeb4c0] hover:text-white"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {/* Auto-reconnect toggle */}
          <div className="pt-1 flex items-center justify-between px-1">
            <div>
              <div className="text-[12px] text-[#d4d8e1]">掉线自动重连</div>
              <div className="text-[11px] text-[#9aa1ae]">热插拔或复位后自动恢复</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={session.autoReconnect}
              onClick={() =>
                updateSession(
                  session.id,
                  { autoReconnect: !session.autoReconnect },
                  true
                )
              }
              className={`w-[38px] h-[20px] rounded-full p-0.5 transition-colors cursor-pointer ${
                session.autoReconnect ? "bg-[#4582f7]" : "bg-[#383c46]"
              }`}
            >
              <span
                className={`block w-[16px] h-[16px] rounded-full bg-white transition-transform ${
                  session.autoReconnect ? "translate-x-[18px]" : "translate-x-0"
                }`}
              />
            </button>
          </div>
        </section>

        {/* Modem Control Lines */}
        <section className="space-y-2.5 pt-3 border-t border-[#383c46]">
          <div className="px-1 text-[12px] font-medium text-[#b4bac6]">调制解调器线路</div>
          <div className="grid grid-cols-2 gap-2">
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
                className={`h-[30px] rounded-[6px] px-2.5 flex items-center justify-between text-[12px] font-mono-ide font-medium border transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
                  active
                    ? "bg-[#1f3d2b] border-[#34694a] text-[#66e098]"
                    : "bg-[#1b1d22] border-[#383c46] text-[#c5cad4] hover:border-[#505665] hover:text-white"
                }`}
              >
                <span>{name}</span>
                <span>{active ? "ON" : "OFF"}</span>
              </button>
            ))}
          </div>

          <div className="grid grid-cols-4 gap-1.5 pt-0.5">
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
                className="px-1.5 py-1.5 rounded-[5px] bg-[#1b1d22] border border-[#383c46] text-center"
              >
                <div className="text-[11px] text-[#9aa1ae] font-mono-ide">{label}</div>
                <div
                  className={`text-[11.5px] font-mono-ide font-medium mt-0.5 ${
                    state === true
                      ? "text-[#66e098]"
                      : state === false
                        ? "text-[#c5cad4]"
                        : "text-[#7c8391]"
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
      <div className="shrink-0 p-3 border-t border-[#383c46] space-y-2 bg-[#202228]">
        {session.error && (
          <div className="px-2.5 py-2 rounded-[6px] bg-[#46252b] border border-[#783d46] text-[#ffb0b8] text-[12px] leading-snug break-all">
            {session.error}
          </div>
        )}
        <button
          type="button"
          onClick={() => void toggleConnect(session.id)}
          disabled={!session.port && !locked}
          className={`w-full h-[34px] rounded-[6px] flex items-center justify-center gap-1.5 text-[13px] font-medium transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
            locked
              ? "bg-[#4a262c] text-[#ff8a95] hover:bg-[#5c2f36] border border-[#783d46]"
              : "bg-[#4582f7] text-white hover:bg-[#5991ff]"
          }`}
        >
          {locked ? (
            <>
              <Square className="w-3.5 h-3.5 fill-current" />
              <span>
                {reconnecting ? "取消等待重连" : opening ? "取消连接" : "断开串口"}
              </span>
            </>
          ) : (
            <>
              {session.port ? (
                <Play className="w-3.5 h-3.5 fill-current" />
              ) : (
                <Cable className="w-4 h-4" />
              )}
              <span>{session.port ? `连接 ${session.port}` : "无可用串口"}</span>
            </>
          )}
        </button>
      </div>
    </div>
  );
}

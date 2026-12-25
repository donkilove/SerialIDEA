import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ChevronDown,
  Command,
  Copy,
  Minus,
  Play,
  Plus,
  RefreshCw,
  Search,
  Square,
  X,
} from "lucide-react";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

export function TitleBar() {
  const ports = useWorkbenchStore((s) => s.ports);
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const updateSession = useWorkbenchStore((s) => s.updateSession);
  const toggleConnect = useWorkbenchStore((s) => s.toggleConnect);
  const refreshPorts = useWorkbenchStore((s) => s.refreshPorts);
  const addSession = useWorkbenchStore((s) => s.addSession);
  const setCommandPaletteOpen = useWorkbenchStore((s) => s.setCommandPaletteOpen);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];
  const [isMaximized, setIsMaximized] = useState(false);
  const [portMenuOpen, setPortMenuOpen] = useState(false);

  const appWindow = getCurrentWindow();

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    appWindow.isMaximized().then(setIsMaximized).catch(() => {});
    appWindow
      .onResized(() => {
        appWindow.isMaximized().then(setIsMaximized).catch(() => {});
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, [appWindow]);

  const connected = session.status === "connected";
  const opening = session.status === "opening";
  const reconnecting = session.status === "reconnecting";
  const busy = connected || opening || reconnecting;

  const frameSpec = `${session.baud} · ${session.bits}${session.parity}${session.stop}`;

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={() => {
        void appWindow.toggleMaximize();
      }}
      className="h-[42px] shrink-0 flex items-center justify-between bg-[#1d1f23] pl-3 pr-0 select-none text-[#f0f2f6]"
    >
      {/* Left: Brand badge + Port switcher + Frame spec pill */}
      <div className="flex items-center gap-2 min-w-0">
        <div
          data-tauri-drag-region
          className="w-[24px] h-[24px] rounded-[6px] bg-gradient-to-br from-[#2bb6a8] to-[#4582f7] flex items-center justify-center text-[11px] font-bold text-white tracking-tight shrink-0 shadow-xs"
        >
          CT
        </div>

        {/* Port / Session quick switcher */}
        <div className="relative">
          <button
            type="button"
            onClick={() => setPortMenuOpen((v) => !v)}
            disabled={busy}
            title={busy ? "连接或等待重连期间锁定端口选择" : "切换当前标签页串口"}
            className="h-[28px] px-2.5 rounded-[6px] flex items-center gap-1.5 text-[13px] font-medium text-[#f0f2f6] hover:bg-[#313540] disabled:opacity-75 disabled:hover:bg-transparent transition-colors cursor-pointer"
          >
            <span className="truncate max-w-[150px]">
              {session.port || "未检测到串口"}
            </span>
            <ChevronDown className="w-4 h-4 text-[#aeb4c0]" />
          </button>

          {portMenuOpen && (
            <>
              <div
                className="fixed inset-0 z-40"
                onClick={() => setPortMenuOpen(false)}
              />
              <div className="absolute left-0 top-[34px] z-50 w-[280px] rounded-[8px] bg-[#2a2d34] border border-[#4b505d] shadow-2xl py-1">
                <div className="px-3 py-1.5 flex items-center justify-between text-[12px] text-[#c5cad4] border-b border-[#383c46]">
                  <span>可用串口 ({ports.length})</span>
                  <button
                    type="button"
                    onClick={() => void refreshPorts()}
                    className="p-1 rounded hover:bg-[#3a3e49] text-[#f0f2f6] cursor-pointer"
                    title="刷新串口列表"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                  </button>
                </div>
                {ports.length === 0 ? (
                  <div className="px-3 py-3 text-[12px] text-[#aeb4c0]">
                    未检测到可用硬件串口，请插入 USB 转串口设备。
                  </div>
                ) : (
                  <div className="max-h-[240px] overflow-y-auto py-1">
                    {ports.map((p) => {
                      const active = p.name === session.port;
                      return (
                        <button
                          key={p.name}
                          type="button"
                          onClick={() => {
                            updateSession(session.id, { port: p.name, error: null }, true);
                            setPortMenuOpen(false);
                          }}
                          className={`w-full px-3 py-2 text-left flex items-center justify-between gap-2 text-[13px] hover:bg-[#2f4b7c]/70 cursor-pointer ${
                            active ? "bg-[#2f4b7c]/55 text-white" : "text-[#f0f2f6]"
                          }`}
                        >
                          <div className="min-w-0">
                            <div className="font-mono-ide font-medium">{p.name}</div>
                            <div className="text-[11.5px] text-[#b4bac6] truncate">
                              {p.description}
                            </div>
                          </div>
                          {active && (
                            <span className="w-2 h-2 rounded-full bg-[#5cd68d] shrink-0" />
                          )}
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            </>
          )}
        </div>

        {/* Frame config context pill */}
        <div
          data-tauri-drag-region
          className="h-[26px] px-2.5 rounded-[6px] flex items-center gap-2 text-[12px] font-mono-ide text-[#c5cad4] bg-[#24262c] border border-[#383c46]"
        >
          <span
            className={`w-2 h-2 rounded-full ${
              connected
                ? "bg-[#5cd68d]"
                : opening || reconnecting
                  ? "bg-[#f5b971] animate-pulse"
                  : "bg-[#828996]"
            }`}
          />
          <span>{frameSpec}</span>
        </div>
      </div>

      {/* Center drag spacer */}
      <div data-tauri-drag-region className="flex-1 h-full" />

      {/* Right: Run Configuration / Connect Controls + Utility Icons + Window Caption Buttons */}
      <div className="flex items-center h-full">
        <div className="flex items-center gap-1.5 mr-2.5">
          <button
            type="button"
            onClick={() => addSession()}
            title="新建串口会话标签 (Ctrl+T)"
            className="h-[28px] px-2.5 rounded-[6px] flex items-center gap-1 text-[12.5px] text-[#d4d8e1] hover:bg-[#313540] hover:text-white transition-colors cursor-pointer"
          >
            <Plus className="w-4 h-4" />
            <span>新会话</span>
          </button>

          <div className="h-[16px] w-[1px] bg-[#383c46] mx-0.5" />

          <button
            type="button"
            onClick={() => void toggleConnect(session.id)}
            disabled={!session.port && !busy}
            title={
              connected
                ? "断开串口连接 (F5)"
                : reconnecting
                  ? "取消等待设备回归"
                  : opening
                    ? "取消连接"
                    : `连接 ${session.port || "串口"} (F5)`
            }
            className={`h-[28px] px-3 rounded-[6px] flex items-center gap-1.5 text-[12.5px] font-medium transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
              busy
                ? "bg-[#4a262c] text-[#ff828e] hover:bg-[#5c2f36] border border-[#783d46]"
                : "bg-[#1f3d2b] text-[#66e098] hover:bg-[#274d36] border border-[#34694a]"
            }`}
          >
            {busy ? (
              <>
                <Square className="w-3.5 h-3.5 fill-current" />
                <span>{reconnecting ? "取消重连" : opening ? "取消" : "断开"}</span>
              </>
            ) : (
              <>
                <Play className="w-3.5 h-3.5 fill-current" />
                <span>连接</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title="随处搜索命令与指令 (Ctrl+K)"
            className="w-[30px] h-[28px] rounded-[6px] flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white transition-colors cursor-pointer"
          >
            <Search className="w-4 h-4" />
          </button>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title="快捷命令面板 (Ctrl+K)"
            className="w-[30px] h-[28px] rounded-[6px] flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white transition-colors cursor-pointer"
          >
            <Command className="w-4 h-4" />
          </button>
        </div>

        {/* Native Windows Caption Controls */}
        <div className="flex items-center h-full">
          <button
            type="button"
            onClick={() => void appWindow.minimize()}
            title="最小化"
            className="w-[44px] h-full flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white transition-colors cursor-pointer"
          >
            <Minus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => void appWindow.toggleMaximize()}
            title={isMaximized ? "还原" : "最大化"}
            className="w-[44px] h-full flex items-center justify-center text-[#c5cad4] hover:bg-[#313540] hover:text-white transition-colors cursor-pointer"
          >
            {isMaximized ? (
              <Copy className="w-3.5 h-3.5 rotate-90" />
            ) : (
              <Square className="w-3.5 h-3.5" />
            )}
          </button>
          <button
            type="button"
            onClick={() => void appWindow.close()}
            title="关闭"
            className="w-[44px] h-full flex items-center justify-center text-[#c5cad4] hover:bg-[#d93629] hover:text-white transition-colors cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>
    </header>
  );
}

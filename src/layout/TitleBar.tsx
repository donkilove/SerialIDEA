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

  const parityLetter = session.parity;
  const frameSpec = `${session.baud} · ${session.bits}${parityLetter}${session.stop}`;

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={() => {
        void appWindow.toggleMaximize();
      }}
      className="h-[38px] shrink-0 flex items-center justify-between bg-[#18181a] pl-2.5 pr-0 select-none text-[#dfe1e5]"
    >
      {/* Left: Brand badge + Port switcher + Frame spec pill (mirrors OpenIDEA top-left) */}
      <div className="flex items-center gap-1.5 min-w-0">
        <div
          data-tauri-drag-region
          className="w-[22px] h-[22px] rounded-[5px] bg-gradient-to-br from-[#26a69a] to-[#3574f0] flex items-center justify-center text-[10px] font-bold text-white tracking-tight shrink-0 shadow-xs"
        >
          CT
        </div>

        {/* Port / Session quick switcher */}
        <div className="relative">
          <button
            type="button"
            onClick={() => setPortMenuOpen((v) => !v)}
            disabled={connected || opening}
            title={connected ? "已连接期间锁定端口选择" : "切换当前标签页串口"}
            className="h-[26px] px-2 rounded-[5px] flex items-center gap-1.5 text-[12px] font-medium hover:bg-[#2b2d30] disabled:opacity-75 disabled:hover:bg-transparent transition-colors cursor-pointer"
          >
            <span className="truncate max-w-[140px]">
              {session.port || "未检测到串口"}
            </span>
            <ChevronDown className="w-3.5 h-3.5 text-[#868a91]" />
          </button>

          {portMenuOpen && (
            <>
              <div
                className="fixed inset-0 z-40"
                onClick={() => setPortMenuOpen(false)}
              />
              <div className="absolute left-0 top-[30px] z-50 w-[260px] rounded-[8px] bg-[#25262b] border border-[#393b40] shadow-2xl py-1">
                <div className="px-2.5 py-1 flex items-center justify-between text-[11px] text-[#868a91] border-b border-[#2b2d30]">
                  <span>可用串口 ({ports.length})</span>
                  <button
                    type="button"
                    onClick={() => void refreshPorts()}
                    className="p-1 rounded hover:bg-[#32343a] text-[#dfe1e5] cursor-pointer"
                    title="刷新串口列表"
                  >
                    <RefreshCw className="w-3 h-3" />
                  </button>
                </div>
                {ports.length === 0 ? (
                  <div className="px-3 py-3 text-[11px] text-[#868a91]">
                    未检测到可用硬件串口，请插入 USB 转串口设备。
                  </div>
                ) : (
                  <div className="max-h-[220px] overflow-y-auto py-1">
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
                          className={`w-full px-2.5 py-1.5 text-left flex items-center justify-between gap-2 text-[12px] hover:bg-[#2e436e]/60 cursor-pointer ${
                            active ? "bg-[#2e436e]/40 text-white" : "text-[#dfe1e5]"
                          }`}
                        >
                          <div className="min-w-0">
                            <div className="font-mono-ide font-medium">{p.name}</div>
                            <div className="text-[10px] text-[#868a91] truncate">
                              {p.description}
                            </div>
                          </div>
                          {active && (
                            <span className="w-1.5 h-1.5 rounded-full bg-[#6aab73] shrink-0" />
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

        {/* Frame config context pill (like OpenIDEA git branch pill) */}
        <div
          data-tauri-drag-region
          className="h-[24px] px-2 rounded-[5px] flex items-center gap-1.5 text-[11px] font-mono-ide text-[#9da0a8] bg-[#1e1f22] border border-[#2b2d30]"
        >
          <span
            className={`w-1.5 h-1.5 rounded-full ${
              connected
                ? "bg-[#6aab73]"
                : opening
                  ? "bg-[#cf8e6d] animate-pulse"
                  : "bg-[#6f737a]"
            }`}
          />
          <span>{frameSpec}</span>
        </div>
      </div>

      {/* Center drag spacer */}
      <div data-tauri-drag-region className="flex-1 h-full" />

      {/* Right: Run Configuration / Connect Controls + Utility Icons + Window Caption Buttons */}
      <div className="flex items-center h-full">
        {/* Run widget cluster (mirrors OpenIDEA top-right Run bar) */}
        <div className="flex items-center gap-1 mr-2">
          <button
            type="button"
            onClick={() => addSession()}
            title="新建串口会话标签 (Ctrl+T)"
            className="h-[26px] px-2 rounded-[5px] flex items-center gap-1 text-[11px] text-[#bcbec4] hover:bg-[#2b2d30] hover:text-white transition-colors cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>新会话</span>
          </button>

          <div className="h-[14px] w-[1px] bg-[#2b2d30] mx-0.5" />

          <button
            type="button"
            onClick={() => void toggleConnect(session.id)}
            disabled={!session.port && !connected && !opening}
            title={
              connected
                ? "断开串口连接"
                : opening
                  ? "取消连接"
                  : `连接 ${session.port || "串口"}`
            }
            className={`h-[26px] px-2.5 rounded-[5px] flex items-center gap-1.5 text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed ${
              connected || opening
                ? "bg-[#3c2427] text-[#f75464] hover:bg-[#4e2a2f] border border-[#5e3137]"
                : "bg-[#243829] text-[#6aab73] hover:bg-[#2c4632] border border-[#32523a]"
            }`}
          >
            {connected || opening ? (
              <>
                <Square className="w-3 h-3 fill-current" />
                <span>{opening ? "取消" : "断开"}</span>
              </>
            ) : (
              <>
                <Play className="w-3 h-3 fill-current" />
                <span>连接</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title="快捷命令面板 (Ctrl+K)"
            className="w-[28px] h-[26px] rounded-[5px] flex items-center justify-center text-[#9da0a8] hover:bg-[#2b2d30] hover:text-[#dfe1e5] transition-colors cursor-pointer"
          >
            <Search className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title="快捷键与操作 (Ctrl+K)"
            className="w-[28px] h-[26px] rounded-[5px] flex items-center justify-center text-[#9da0a8] hover:bg-[#2b2d30] hover:text-[#dfe1e5] transition-colors cursor-pointer"
          >
            <Command className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Native Windows Caption Controls */}
        <div className="flex items-center h-full">
          <button
            type="button"
            onClick={() => void appWindow.minimize()}
            title="最小化"
            className="w-[42px] h-full flex items-center justify-center text-[#9da0a8] hover:bg-[#2b2d30] hover:text-white transition-colors cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void appWindow.toggleMaximize()}
            title={isMaximized ? "还原" : "最大化"}
            className="w-[42px] h-full flex items-center justify-center text-[#9da0a8] hover:bg-[#2b2d30] hover:text-white transition-colors cursor-pointer"
          >
            {isMaximized ? (
              <Copy className="w-3 h-3 rotate-90" />
            ) : (
              <Square className="w-3 h-3" />
            )}
          </button>
          <button
            type="button"
            onClick={() => void appWindow.close()}
            title="关闭"
            className="w-[42px] h-full flex items-center justify-center text-[#9da0a8] hover:bg-[#c42b1c] hover:text-white transition-colors cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    </header>
  );
}

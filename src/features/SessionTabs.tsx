import { Plus, X } from "lucide-react";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

export function SessionTabs() {
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const setActiveSession = useWorkbenchStore((s) => s.setActiveSession);
  const addSession = useWorkbenchStore((s) => s.addSession);
  const closeSession = useWorkbenchStore((s) => s.closeSession);

  return (
    <div className="h-[34px] shrink-0 flex items-center bg-[#1b1c1f] border-b border-[#2b2d30] px-1 overflow-x-auto select-none">
      <div className="flex items-center h-full">
        {sessions.map((s) => {
          const active = s.id === activeSessionId;
          const connected = s.status === "connected";
          const opening = s.status === "opening";
          return (
            <div
              key={s.id}
              onClick={() => setActiveSession(s.id)}
              className={`group relative h-full px-3 flex items-center gap-2 text-[12px] cursor-pointer border-r border-[#2b2d30]/70 transition-colors ${
                active
                  ? "bg-[#1e1f22] text-[#dfe1e5]"
                  : "text-[#868a91] hover:bg-[#232428] hover:text-[#bcbec4]"
              }`}
            >
              {active && (
                <span className="absolute bottom-0 left-0 right-0 h-[2px] bg-[#3574f0]" />
              )}
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  connected
                    ? "bg-[#6aab73]"
                    : opening
                      ? "bg-[#cf8e6d] animate-pulse"
                      : "bg-[#5a5d64]"
                }`}
              />
              <span className="font-mono-ide text-[12px] whitespace-nowrap">
                {s.port || s.title}
              </span>
              <span className="font-mono-ide text-[10px] text-[#6f737a] whitespace-nowrap">
                {s.baud}
              </span>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  void closeSession(s.id);
                }}
                title="关闭会话"
                className="w-[16px] h-[16px] rounded flex items-center justify-center text-[#6f737a] opacity-60 group-hover:opacity-100 hover:bg-[#32343a] hover:text-white cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          );
        })}
      </div>

      <button
        type="button"
        onClick={() => addSession()}
        title="新建串口会话 (Ctrl+T)"
        className="ml-1 w-[24px] h-[24px] rounded-[5px] flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer shrink-0"
      >
        <Plus className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}

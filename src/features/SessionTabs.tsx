import { Plus, X } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

export function SessionTabs() {
  const sessionIds = useWorkbenchStore(
    useShallow((s) => s.sessions.map((session) => session.id))
  );
  const addSession = useWorkbenchStore((s) => s.addSession);

  return (
    <div className="h-[38px] shrink-0 flex items-center bg-[#202228] border-b border-[#383c46] px-1 overflow-x-auto select-none">
      <div className="flex items-center h-full">
        {sessionIds.map((id) => (
          <SessionTabItem key={id} sessionId={id} />
        ))}
      </div>

      <button
        type="button"
        onClick={() => addSession()}
        title="新建串口会话 (Ctrl+T)"
        className="ml-1.5 w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer shrink-0"
      >
        <Plus className="w-4 h-4" />
      </button>
    </div>
  );
}

function SessionTabItem({ sessionId }: { sessionId: string }) {
  const session = useWorkbenchStore(
    useShallow((state) => {
      const target = state.sessions.find((candidate) => candidate.id === sessionId);
      return {
        exists: target !== undefined,
        port: target?.port ?? "",
        title: target?.title ?? "",
        baud: target?.baud ?? "",
        status: target?.status ?? "disconnected",
      };
    })
  );
  const active = useWorkbenchStore((s) => s.activeSessionId === sessionId);
  const setActiveSession = useWorkbenchStore((s) => s.setActiveSession);
  const closeSession = useWorkbenchStore((s) => s.closeSession);

  if (!session.exists) return null;

  const connected = session.status === "connected";
  const opening = session.status === "opening" || session.status === "reconnecting";

  return (
    <div
      onClick={() => setActiveSession(sessionId)}
      className={`group relative h-full px-3.5 flex items-center gap-2 text-[13px] cursor-pointer border-r border-[#383c46]/80 transition-colors ${
        active
          ? "bg-[#24262c] text-[#f0f2f6] font-medium"
          : "text-[#aeb4c0] hover:bg-[#2a2d35] hover:text-[#f0f2f6]"
      }`}
    >
      {active && (
        <span className="absolute bottom-0 left-0 right-0 h-[2.5px] bg-[#4582f7]" />
      )}
      <span
        className={`w-2 h-2 rounded-full shrink-0 ${
          connected
            ? "bg-[#5cd68d]"
            : opening
              ? "bg-[#f5b971] animate-pulse"
              : "bg-[#7f8694]"
        }`}
      />
      <span className="font-mono-ide text-[13px] whitespace-nowrap">
        {session.port || session.title}
      </span>
      <span className="font-mono-ide text-[11.5px] text-[#9aa1ae] whitespace-nowrap">
        {session.baud}
      </span>
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          void closeSession(sessionId);
        }}
        title="关闭会话"
        className="w-[18px] h-[18px] rounded flex items-center justify-center text-[#9aa1ae] opacity-70 group-hover:opacity-100 hover:bg-[#3a3f4c] hover:text-white cursor-pointer"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}

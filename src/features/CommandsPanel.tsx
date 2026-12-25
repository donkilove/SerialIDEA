import { useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Folder,
  Minus,
  Play,
  Plus,
  Trash2,
} from "lucide-react";
import { useWorkbenchStore } from "../store/useWorkbenchStore";

const MODE_TAG = { T: "UTF-8", H: "HEX", D: "DEC" } as const;

export function CommandsPanel() {
  const commands = useWorkbenchStore((s) => s.commands);
  const presets = useWorkbenchStore((s) => s.settings.presets);
  const sessions = useWorkbenchStore((s) => s.sessions);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);
  const addCommandPreset = useWorkbenchStore((s) => s.addCommandPreset);
  const deleteCommandPreset = useWorkbenchStore((s) => s.deleteCommandPreset);
  const applyCommandPreset = useWorkbenchStore((s) => s.applyCommandPreset);
  const loadQuickSlot = useWorkbenchStore((s) => s.loadQuickSlot);
  const saveQuickSlot = useWorkbenchStore((s) => s.saveQuickSlot);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const session = sessions.find((s) => s.id === activeSessionId) ?? sessions[0];

  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const [group, setGroup] = useState("常用指令");

  const grouped = useMemo(() => {
    const map = new Map<string, typeof commands>();
    for (const cmd of commands) {
      const g = cmd.group || "未分组";
      const list = map.get(g) ?? [];
      list.push(cmd);
      map.set(g, list);
    }
    return Array.from(map.entries());
  }, [commands]);

  const handleAdd = async () => {
    const trimmed = name.trim();
    if (!trimmed || !session.input.trim()) return;
    await addCommandPreset({
      group: group.trim() || "常用指令",
      name: trimmed,
      payload: session.input,
      mode: session.sendMode,
      checksum: session.checksum,
      ending: session.ending,
    });
    setName("");
    setAdding(false);
  };

  return (
    <div className="h-full flex flex-col bg-[#1e1f22] rounded-[8px] border border-[#2b2d30] overflow-hidden">
      <div className="h-[34px] shrink-0 px-3 flex items-center justify-between border-b border-[#2b2d30]">
        <span className="text-[12px] font-medium text-[#dfe1e5]">指令库与预设</span>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => setAdding((v) => !v)}
            title="将当前发送框内容保存为指令"
            className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("commands")}
            title="收起面板"
            className="w-[22px] h-[22px] rounded flex items-center justify-center text-[#868a91] hover:bg-[#2b2d30] hover:text-[#dfe1e5] cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {adding && (
        <div className="p-2.5 bg-[#1b1c1f] border-b border-[#2b2d30] space-y-1.5">
          <div className="text-[11px] text-[#868a91]">
            保存当前输入（{MODE_TAG[session.sendMode]}）：
            <span className="font-mono-ide text-[#dfe1e5] ml-1">
              {session.input || "(发送框为空)"}
            </span>
          </div>
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="指令名称，如：读取温度"
            className="w-full h-[26px] px-2 rounded-[5px] bg-[#18181a] border border-[#32343a] text-[12px] text-[#dfe1e5] focus:border-[#3574f0] focus:outline-none"
          />
          <div className="flex gap-1.5">
            <input
              type="text"
              value={group}
              onChange={(e) => setGroup(e.target.value)}
              placeholder="分组名"
              className="flex-1 min-w-0 h-[26px] px-2 rounded-[5px] bg-[#18181a] border border-[#32343a] text-[12px] text-[#dfe1e5] focus:border-[#3574f0] focus:outline-none"
            />
            <button
              type="button"
              onClick={() => void handleAdd()}
              disabled={!name.trim() || !session.input.trim()}
              className="px-2.5 h-[26px] rounded-[5px] bg-[#3574f0] text-white text-[11px] hover:bg-[#4682f5] disabled:opacity-40 cursor-pointer"
            >
              保存
            </button>
          </div>
        </div>
      )}

      {/* Tree-style command library */}
      <div className="flex-1 overflow-y-auto px-2 py-2 space-y-1">
        {grouped.map(([grp, items]) => {
          const isCollapsed = !!collapsed[grp];
          return (
            <div key={grp}>
              <button
                type="button"
                onClick={() =>
                  setCollapsed((c) => ({ ...c, [grp]: !c[grp] }))
                }
                className="w-full h-[25px] px-1.5 rounded-[5px] flex items-center gap-1.5 text-[12px] text-[#bcbec4] hover:bg-[#27282d] cursor-pointer"
              >
                {isCollapsed ? (
                  <ChevronRight className="w-3.5 h-3.5 text-[#868a91]" />
                ) : (
                  <ChevronDown className="w-3.5 h-3.5 text-[#868a91]" />
                )}
                <Folder className="w-3.5 h-3.5 text-[#9da0a8]" />
                <span className="truncate">{grp}</span>
                <span className="ml-auto text-[10px] text-[#6f737a] font-mono-ide">
                  {items.length}
                </span>
              </button>

              {!isCollapsed && (
                <div className="pl-4 mt-0.5 space-y-0.5">
                  {items.map((cmd) => (
                    <div
                      key={cmd.id}
                      onClick={() => void applyCommandPreset(session.id, cmd, false)}
                      className="group px-2 py-1.5 rounded-[5px] hover:bg-[#27282d] flex items-start gap-1.5 cursor-pointer"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span className="text-[12px] text-[#dfe1e5] truncate">
                            {cmd.name}
                          </span>
                          <span className="px-1 rounded text-[9px] font-mono-ide bg-[#25262b] text-[#868a91] shrink-0">
                            {MODE_TAG[cmd.mode]}
                          </span>
                        </div>
                        <div className="text-[10px] font-mono-ide text-[#868a91] truncate mt-0.5">
                          {cmd.payload}
                        </div>
                      </div>
                      <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void applyCommandPreset(session.id, cmd, true);
                          }}
                          title="直接发送"
                          className="w-[20px] h-[20px] rounded flex items-center justify-center text-[#6aab73] hover:bg-[#243829] cursor-pointer"
                        >
                          <Play className="w-3 h-3 fill-current" />
                        </button>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void deleteCommandPreset(cmd.id);
                          }}
                          title="删除指令"
                          className="w-[20px] h-[20px] rounded flex items-center justify-center text-[#868a91] hover:text-[#f75464] hover:bg-[#3c2427] cursor-pointer"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* Legacy 8 Quick Slots for fast keyboard/mouse workflows */}
      <div className="shrink-0 p-2.5 border-t border-[#2b2d30] bg-[#1b1c1f] space-y-1.5">
        <div className="flex items-center justify-between text-[10px] text-[#868a91]">
          <span>快速槽位 (1–8)</span>
          <span>左键载入 · 右键保存</span>
        </div>
        <div className="grid grid-cols-4 gap-1">
          {Array.from({ length: 8 }, (_, slot) => {
            const val = presets[slot] || "";
            const saved = val.length > 0;
            return (
              <button
                key={slot}
                type="button"
                title={saved ? `槽位 #${slot + 1}: ${val}` : `空槽位 #${slot + 1}（右键保存）`}
                onClick={() => loadQuickSlot(session.id, slot)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  void saveQuickSlot(session.id, slot);
                }}
                className={`h-[24px] rounded-[4px] font-mono-ide text-[11px] border transition-colors cursor-pointer ${
                  saved
                    ? "bg-[#25262b] border-[#393b40] text-[#6aab73] hover:border-[#6aab73]"
                    : "bg-[#18181a] border-[#2b2d30] text-[#6f737a] hover:text-[#dfe1e5]"
                }`}
              >
                #{slot + 1}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

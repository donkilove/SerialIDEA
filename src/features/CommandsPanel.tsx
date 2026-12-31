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
import { previewPayload } from "../lib/ipc";
import { useActiveSession, useWorkbenchStore } from "../store/useWorkbenchStore";

const MODE_TAG = { T: "UTF-8", H: "HEX", D: "DEC" } as const;

export function CommandsPanel() {
  const commands = useWorkbenchStore((s) => s.commands);
  const presets = useWorkbenchStore((s) => s.settings.presets);
  const session = useActiveSession((s) => ({
    id: s.id,
    input: s.input,
    sendMode: s.sendMode,
    checksum: s.checksum,
    ending: s.ending,
  }));
  const addCommandPreset = useWorkbenchStore((s) => s.addCommandPreset);
  const deleteCommandPreset = useWorkbenchStore((s) => s.deleteCommandPreset);
  const applyCommandPreset = useWorkbenchStore((s) => s.applyCommandPreset);
  const loadQuickSlot = useWorkbenchStore((s) => s.loadQuickSlot);
  const saveQuickSlot = useWorkbenchStore((s) => s.saveQuickSlot);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);

  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const [group, setGroup] = useState("常用指令");
  const [formError, setFormError] = useState<string | null>(null);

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
    try {
      await previewPayload(
        session.input,
        session.sendMode,
        session.checksum,
        session.ending
      );
    } catch (err) {
      setFormError(String(err));
      return;
    }
    const saved = await addCommandPreset({
      group: group.trim() || "常用指令",
      name: trimmed,
      payload: session.input,
      mode: session.sendMode,
      checksum: session.checksum,
      ending: session.ending,
    });
    if (saved) {
      setName("");
      setFormError(null);
      setAdding(false);
    }
  };

  return (
    <div className="h-full flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
      <div className="h-[38px] shrink-0 px-3 flex items-center justify-between border-b border-[#383c46]">
        <span className="text-[13px] font-semibold text-[#f0f2f6]">指令库与预设</span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setAdding((v) => !v)}
            title="将当前发送框内容保存为指令"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Plus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => toggleLeftPanel("commands")}
            title="收起面板"
            className="w-[26px] h-[26px] rounded-[5px] flex items-center justify-center text-[#b4bac6] hover:bg-[#343844] hover:text-white cursor-pointer"
          >
            <Minus className="w-4 h-4" />
          </button>
        </div>
      </div>

      {adding && (
        <div className="p-3 bg-[#202228] border-b border-[#383c46] space-y-2">
          <div className="text-[12px] text-[#b4bac6] truncate">
            当前输入（{MODE_TAG[session.sendMode]}）：
            <span className="font-mono-ide text-[#f0f2f6] ml-1">
              {session.input || "(发送框为空)"}
            </span>
          </div>
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="指令名称，如：读取温度"
            className="w-full h-[30px] px-2.5 rounded-[6px] bg-[#1b1d22] border border-[#464b58] text-[12.5px] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
          />
          <div className="flex gap-1.5">
            <input
              type="text"
              value={group}
              onChange={(e) => setGroup(e.target.value)}
              placeholder="分组名"
              className="flex-1 min-w-0 h-[30px] px-2.5 rounded-[6px] bg-[#1b1d22] border border-[#464b58] text-[12.5px] text-[#f0f2f6] focus:border-[#5590ff] focus:outline-none"
            />
            <button
              type="button"
              onClick={() => void handleAdd()}
              disabled={!name.trim() || !session.input.trim()}
              className="px-3 h-[30px] rounded-[6px] bg-[#4582f7] text-white text-[12.5px] font-medium hover:bg-[#5991ff] disabled:opacity-40 cursor-pointer"
            >
              保存
            </button>
          </div>
          {formError && <div className="text-[11.5px] text-[#ff9aa4]">{formError}</div>}
        </div>
      )}

      {/* Tree-style command library */}
      <div className="flex-1 overflow-y-auto px-2 py-2.5 space-y-1.5">
        {grouped.map(([grp, items]) => {
          const isCollapsed = !!collapsed[grp];
          return (
            <div key={grp}>
              <button
                type="button"
                onClick={() =>
                  setCollapsed((c) => ({ ...c, [grp]: !c[grp] }))
                }
                className="w-full h-[30px] px-2 rounded-[6px] flex items-center gap-2 text-[13px] font-medium text-[#d4d8e1] hover:bg-[#2f333d] cursor-pointer"
              >
                {isCollapsed ? (
                  <ChevronRight className="w-4 h-4 text-[#9aa1ae]" />
                ) : (
                  <ChevronDown className="w-4 h-4 text-[#9aa1ae]" />
                )}
                <Folder className="w-4 h-4 text-[#b4bac6]" />
                <span className="truncate">{grp}</span>
                <span className="ml-auto text-[11.5px] text-[#9aa1ae] font-mono-ide">
                  {items.length}
                </span>
              </button>

              {!isCollapsed && (
                <div className="pl-4 mt-1 space-y-1">
                  {items.map((cmd) => (
                    <div
                      key={cmd.id}
                      onClick={() => void applyCommandPreset(session.id, cmd, false)}
                      className="group px-2.5 py-2 rounded-[6px] hover:bg-[#2f333d] flex items-start gap-2 cursor-pointer"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span className="text-[13px] text-[#f0f2f6] truncate">
                            {cmd.name}
                          </span>
                          <span className="px-1.5 py-0.5 rounded text-[10.5px] font-mono-ide bg-[#313540] text-[#c5cad4] shrink-0">
                            {MODE_TAG[cmd.mode]}
                          </span>
                        </div>
                        <div className="text-[12px] font-mono-ide text-[#9aa1ae] truncate mt-0.5">
                          {cmd.payload}
                        </div>
                      </div>
                      <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void applyCommandPreset(session.id, cmd, true);
                          }}
                          title="直接发送"
                          className="w-[24px] h-[24px] rounded flex items-center justify-center text-[#66e098] hover:bg-[#1f3d2b] cursor-pointer"
                        >
                          <Play className="w-3.5 h-3.5 fill-current" />
                        </button>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void deleteCommandPreset(cmd.id);
                          }}
                          title="删除指令"
                          className="w-[24px] h-[24px] rounded flex items-center justify-center text-[#aeb4c0] hover:text-[#ff828e] hover:bg-[#4a262c] cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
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

      {/* Legacy 8 Quick Slots */}
      <div className="shrink-0 p-3 border-t border-[#383c46] bg-[#202228] space-y-2">
        <div className="flex items-center justify-between text-[11.5px] text-[#aeb4c0]">
          <span>快速槽位 (Ctrl+1..8)</span>
          <span>左键载入 · 右键保存</span>
        </div>
        <div className="grid grid-cols-4 gap-1.5">
          {Array.from({ length: 8 }, (_, slot) => {
            const val = presets[slot] || "";
            const saved = val.length > 0;
            return (
              <button
                key={slot}
                type="button"
                title={
                  saved
                    ? `槽位 #${slot + 1} (Ctrl+${slot + 1} 载入 / Ctrl+Shift+${slot + 1} 直发): ${val}`
                    : `空槽位 #${slot + 1}（右键保存当前发送框内容）`
                }
                onClick={() => void loadQuickSlot(session.id, slot, false)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  void saveQuickSlot(session.id, slot);
                }}
                className={`h-[28px] rounded-[5px] font-mono-ide text-[12px] font-medium border transition-colors cursor-pointer ${
                  saved
                    ? "bg-[#2c2f37] border-[#4b505d] text-[#66e098] hover:border-[#66e098]"
                    : "bg-[#1b1d22] border-[#383c46] text-[#9aa1ae] hover:text-white hover:border-[#4b505d]"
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

import {
  Activity,
  Binary,
  BookMarked,
  Bot,
  Cable,
  HardDriveUpload,
  ListOrdered,
  PanelBottom,
} from "lucide-react";
import { useWorkbenchStore } from "../store/useWorkbenchStore";
import type { LeftToolPanel } from "../types/serial";

interface StripeButtonProps {
  active: boolean;
  title: string;
  onClick: () => void;
  children: React.ReactNode;
}

function StripeButton({ active, title, onClick, children }: StripeButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      className={`w-[34px] h-[34px] rounded-[7px] flex items-center justify-center transition-colors cursor-pointer ${
        active
          ? "bg-[#2f4b7c] text-white"
          : "text-[#aeb4c0] hover:bg-[#2f333d] hover:text-white"
      }`}
    >
      {children}
    </button>
  );
}

export function LeftStripe() {
  const leftPanel = useWorkbenchStore((s) => s.leftPanel);
  const toggleLeftPanel = useWorkbenchStore((s) => s.toggleLeftPanel);
  const composerOpen = useWorkbenchStore((s) => s.composerOpen);
  const setComposerOpen = useWorkbenchStore((s) => s.setComposerOpen);
  const plotterOpen = useWorkbenchStore((s) => s.plotterOpen);
  const setPlotterOpen = useWorkbenchStore((s) => s.setPlotterOpen);

  const topItems: { id: Exclude<LeftToolPanel, null>; title: string; icon: React.ReactNode }[] = [
    { id: "ports", title: "串口与参数 (Alt+1)", icon: <Cable className="w-[18px] h-[18px]" /> },
    { id: "commands", title: "指令库与预设 (Alt+2)", icon: <BookMarked className="w-[18px] h-[18px]" /> },
    { id: "transfer", title: "文件发送与抓包 (Alt+3)", icon: <HardDriveUpload className="w-[18px] h-[18px]" /> },
    { id: "autoreply", title: "自动应答规则 (Alt+7)", icon: <Bot className="w-[18px] h-[18px]" /> },
    { id: "sequence", title: "指令序列 / 产测流 (Alt+8)", icon: <ListOrdered className="w-[18px] h-[18px]" /> },
  ];

  return (
    <aside className="w-[44px] shrink-0 bg-[#1d1f23] flex flex-col items-center justify-between py-2 select-none">
      <div className="flex flex-col items-center gap-1.5">
        {topItems.map((item) => (
          <StripeButton
            key={item.id}
            active={leftPanel === item.id}
            title={item.title}
            onClick={() => toggleLeftPanel(item.id)}
          >
            {item.icon}
          </StripeButton>
        ))}
      </div>

      <div className="flex flex-col items-center gap-1.5">
        <StripeButton
          active={plotterOpen}
          title="显示/隐藏实时波形示波器 (Alt+6)"
          onClick={() => setPlotterOpen(!plotterOpen)}
        >
          <Activity className="w-[18px] h-[18px]" />
        </StripeButton>
        <StripeButton
          active={composerOpen}
          title="显示/隐藏底部发送面板 (Alt+4)"
          onClick={() => setComposerOpen(!composerOpen)}
        >
          <PanelBottom className="w-[18px] h-[18px]" />
        </StripeButton>
      </div>
    </aside>
  );
}

export function RightStripe() {
  const rightPanel = useWorkbenchStore((s) => s.rightPanel);
  const toggleRightPanel = useWorkbenchStore((s) => s.toggleRightPanel);

  return (
    <aside className="w-[44px] shrink-0 bg-[#1d1f23] flex flex-col items-center justify-between py-2 select-none">
      <div className="flex flex-col items-center gap-1.5">
        <StripeButton
          active={rightPanel === "inspector"}
          title="帧字节检查器 (Alt+5)"
          onClick={() => toggleRightPanel("inspector")}
        >
          <Binary className="w-[18px] h-[18px]" />
        </StripeButton>
      </div>
      <div />
    </aside>
  );
}

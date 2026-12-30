import { useEffect, useRef } from "react";
import { TitleBar } from "./layout/TitleBar";
import { LeftStripe, RightStripe } from "./layout/ToolStripes";
import { StatusBar } from "./layout/StatusBar";
import { PortsPanel } from "./features/PortsPanel";
import { CommandsPanel } from "./features/CommandsPanel";
import { TransferPanel } from "./features/TransferPanel";
import { AutoReplyPanel } from "./features/AutoReplyPanel";
import { SequencePanel } from "./features/SequencePanel";
import { InspectorPanel } from "./features/InspectorPanel";
import { SessionTabs } from "./features/SessionTabs";
import { TerminalView } from "./features/TerminalView";
import { PlotterView } from "./features/PlotterView";
import { ComposerPanel } from "./features/ComposerPanel";
import { CommandPalette } from "./features/CommandPalette";
import { useWorkbenchStore } from "./store/useWorkbenchStore";

export default function App() {
  const init = useWorkbenchStore((s) => s.init);
  const refreshPorts = useWorkbenchStore((s) => s.refreshPorts);
  const tickRates = useWorkbenchStore((s) => s.tickRates);
  const activeSessionId = useWorkbenchStore((s) => s.activeSessionId);

  const leftPanel = useWorkbenchStore((s) => s.leftPanel);
  const leftWidth = useWorkbenchStore((s) => s.leftWidth);
  const setLeftWidth = useWorkbenchStore((s) => s.setLeftWidth);
  const rightPanel = useWorkbenchStore((s) => s.rightPanel);
  const rightWidth = useWorkbenchStore((s) => s.rightWidth);
  const setRightWidth = useWorkbenchStore((s) => s.setRightWidth);
  const composerOpen = useWorkbenchStore((s) => s.composerOpen);
  const composerHeight = useWorkbenchStore((s) => s.composerHeight);
  const setComposerHeight = useWorkbenchStore((s) => s.setComposerHeight);
  const plotterOpen = useWorkbenchStore((s) => s.plotterOpen);
  const plotterHeight = useWorkbenchStore((s) => s.plotterHeight);
  const setPlotterHeight = useWorkbenchStore((s) => s.setPlotterHeight);

  const dragRef = useRef<
    | { kind: "left" | "right"; startX: number; startSize: number }
    | { kind: "composer" | "plotter"; startY: number; startSize: number }
    | null
  >(null);

  useEffect(() => {
    void init();
    const portTimer = window.setInterval(() => {
      void refreshPorts();
    }, 2000);
    const rateTimer = window.setInterval(() => {
      tickRates();
    }, 1000);
    return () => {
      window.clearInterval(portTimer);
      window.clearInterval(rateTimer);
    };
  }, [init, refreshPorts, tickRates]);

  // Global IDE keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const store = useWorkbenchStore.getState();
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        store.setCommandPaletteOpen(!store.commandPaletteOpen);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "t") {
        e.preventDefault();
        store.addSession();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        store.updateSession(store.activeSessionId, { searchOpen: true });
        return;
      }
      if (e.key === "F5") {
        e.preventDefault();
        void store.toggleConnect(store.activeSessionId);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && !e.altKey) {
        const digitMatch = /^Digit([1-8])$/.exec(e.code);
        if (digitMatch) {
          e.preventDefault();
          const slot = Number(digitMatch[1]) - 1;
          void store.loadQuickSlot(store.activeSessionId, slot, e.shiftKey);
          return;
        }
      }
      if (e.altKey && e.key === "1") {
        e.preventDefault();
        store.toggleLeftPanel("ports");
      } else if (e.altKey && e.key === "2") {
        e.preventDefault();
        store.toggleLeftPanel("commands");
      } else if (e.altKey && e.key === "3") {
        e.preventDefault();
        store.toggleLeftPanel("transfer");
      } else if (e.altKey && e.key === "4") {
        e.preventDefault();
        store.setComposerOpen(!store.composerOpen);
      } else if (e.altKey && e.key === "5") {
        e.preventDefault();
        store.toggleRightPanel("inspector");
      } else if (e.altKey && e.key === "6") {
        e.preventDefault();
        store.setPlotterOpen(!store.plotterOpen);
      } else if (e.altKey && e.key === "7") {
        e.preventDefault();
        store.toggleLeftPanel("autoreply");
      } else if (e.altKey && e.key === "8") {
        e.preventDefault();
        store.toggleLeftPanel("sequence");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // Split-pane pointer drag handler
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      if (drag.kind === "left") {
        setLeftWidth(drag.startSize + (e.clientX - drag.startX));
      } else if (drag.kind === "right") {
        setRightWidth(drag.startSize - (e.clientX - drag.startX));
      } else if (drag.kind === "composer") {
        setComposerHeight(drag.startSize - (e.clientY - drag.startY));
      } else if (drag.kind === "plotter") {
        setPlotterHeight(drag.startSize + (e.clientY - drag.startY));
      }
    };
    const onUp = () => {
      dragRef.current = null;
      document.body.style.cursor = "";
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [setLeftWidth, setRightWidth, setComposerHeight, setPlotterHeight]);

  return (
    <div className="h-screen w-screen flex flex-col bg-[#1d1f23] text-[#f0f2f6] overflow-hidden">
      <TitleBar />

      {/* OpenIDEA Islands Body */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        <LeftStripe />

        {/* Left Collapsible Tool Window Island */}
        {leftPanel && (
          <>
            <div style={{ width: leftWidth }} className="shrink-0 h-full pb-1">
              {leftPanel === "ports" && <PortsPanel />}
              {leftPanel === "commands" && <CommandsPanel />}
              {leftPanel === "transfer" && <TransferPanel />}
              {leftPanel === "autoreply" && <AutoReplyPanel />}
              {leftPanel === "sequence" && <SequencePanel />}
            </div>
            <div
              onMouseDown={(e) => {
                dragRef.current = {
                  kind: "left",
                  startX: e.clientX,
                  startSize: leftWidth,
                };
                document.body.style.cursor = "col-resize";
              }}
              className="w-[6px] shrink-0 cursor-col-resize hover:bg-[#4582f7]/45 transition-colors rounded"
            />
          </>
        )}

        {/* Center Main Serial Workspace Island */}
        <main className="flex-1 min-w-0 h-full pb-1 flex flex-col">
          <div className="flex-1 min-h-0 flex flex-col bg-[#24262c] rounded-[8px] border border-[#383c46] overflow-hidden">
            <SessionTabs />
            {plotterOpen && (
              <>
                <PlotterView key={`plotter-${activeSessionId}`} height={plotterHeight} />
                <div
                  onMouseDown={(e) => {
                    dragRef.current = {
                      kind: "plotter",
                      startY: e.clientY,
                      startSize: plotterHeight,
                    };
                    document.body.style.cursor = "row-resize";
                  }}
                  className="h-[5px] shrink-0 cursor-row-resize bg-transparent hover:bg-[#4582f7]/55 transition-colors"
                />
              </>
            )}
            <TerminalView key={activeSessionId} />

            {composerOpen && (
              <>
                <div
                  onMouseDown={(e) => {
                    dragRef.current = {
                      kind: "composer",
                      startY: e.clientY,
                      startSize: composerHeight,
                    };
                    document.body.style.cursor = "row-resize";
                  }}
                  className="h-[5px] shrink-0 cursor-row-resize bg-transparent hover:bg-[#4582f7]/55 transition-colors"
                />
                <ComposerPanel key={`composer-${activeSessionId}`} height={composerHeight} />
              </>
            )}
          </div>
        </main>

        {/* Right Collapsible Data Inspector Island */}
        {rightPanel && (
          <>
            <div
              onMouseDown={(e) => {
                dragRef.current = {
                  kind: "right",
                  startX: e.clientX,
                  startSize: rightWidth,
                };
                document.body.style.cursor = "col-resize";
              }}
              className="w-[6px] shrink-0 cursor-col-resize hover:bg-[#4582f7]/45 transition-colors rounded"
            />
            <div style={{ width: rightWidth }} className="shrink-0 h-full pb-1">
              <InspectorPanel />
            </div>
          </>
        )}

        <RightStripe />
      </div>

      <StatusBar />
      <CommandPalette />
    </div>
  );
}

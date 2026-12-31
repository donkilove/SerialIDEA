import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

class AppErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div className="h-screen w-screen bg-[#1d1f23] text-[#f0f2f6] p-6 flex flex-col gap-3 select-text overflow-auto">
          <div className="text-[15px] font-semibold text-[#ff828e]">
            SerialIDEA 界面渲染异常
          </div>
          <pre className="p-3 rounded-[6px] bg-[#24262c] border border-[#383c46] font-mono-ide text-[12px] text-[#ffb0b8] whitespace-pre-wrap break-all">
            {this.state.error.stack || this.state.error.message}
          </pre>
        </div>
      );
    }
    return this.props.children;
  }
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <AppErrorBoundary>
      <App />
    </AppErrorBoundary>
  </React.StrictMode>
);

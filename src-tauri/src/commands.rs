use serde::Deserialize;
use serialidea_core::codec;
use serialidea_core::highlight::{self, ByteInspection, OwnedHighlightedLine};
use serialidea_core::link::{self, Config, PortInfo};
use serialidea_core::plotter::{PlotProtocol, PlotterSnapshot};
use serialidea_core::rx_stream::{self, TextEncoding};
use serialidea_core::session::{
    BatchSink, DEFAULT_PORT_POLL_INTERVAL, PortSink, SessionBatch, SessionManager,
};
use serialidea_core::settings::{
    self, AutoReplyRule, CommandPreset, CommandSequence, HighlightRule, Settings, WorkbenchLayout,
};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::State;
use tauri::ipc::Channel;

struct TauriChannelSink(Channel<SessionBatch>);

impl BatchSink for TauriChannelSink {
    fn send(&self, batch: SessionBatch) -> Result<(), String> {
        self.0.send(batch).map_err(|err| err.to_string())
    }
}

struct TauriPortSink(Channel<Vec<PortInfo>>);

impl PortSink for TauriPortSink {
    fn send(&self, ports: Vec<PortInfo>) -> Result<(), String> {
        self.0.send(ports).map_err(|err| err.to_string())
    }
}

fn default_frame_mode() -> char {
    link::DEFAULT_FRAME_MODE
}

fn default_frame_timeout_ms() -> u64 {
    link::DEFAULT_FRAME_TIMEOUT_MS
}

fn default_auto_reconnect() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct ConnectConfig {
    pub port: String,
    pub baud: u32,
    pub bits: u8,
    pub stop: u8,
    pub parity: char,
    pub flow: char,
    #[serde(default = "default_frame_mode")]
    pub frame_mode: char,
    #[serde(default = "default_frame_timeout_ms")]
    pub frame_timeout_ms: u64,
    #[serde(default)]
    pub preserve_log: bool,
    #[serde(default = "default_auto_reconnect")]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub text_encoding: TextEncoding,
}

#[tauri::command]
pub fn list_ports(manager: State<'_, SessionManager>) -> Vec<PortInfo> {
    manager.refresh_ports_now()
}

#[tauri::command]
pub fn subscribe_ports(
    on_ports: Channel<Vec<PortInfo>>,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.start_port_monitor(DEFAULT_PORT_POLL_INTERVAL, TauriPortSink(on_ports))
}

#[tauri::command]
pub fn load_settings() -> Settings {
    Settings::load()
}

#[tauri::command]
pub fn save_settings(settings: Settings) -> Result<(), String> {
    settings
        .save()
        .map_err(|err| format!("保存设置失败：{err}"))
}

#[tauri::command]
pub fn load_commands() -> Vec<CommandPreset> {
    settings::load_commands()
}

#[tauri::command]
pub fn save_commands(commands: Vec<CommandPreset>) -> Result<(), String> {
    settings::save_commands(&commands).map_err(|err| format!("保存指令库失败：{err}"))
}

#[tauri::command]
pub fn load_highlights() -> Vec<HighlightRule> {
    settings::load_highlights()
}

#[tauri::command]
pub fn save_highlights(
    rules: Vec<HighlightRule>,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    settings::save_highlights(&rules).map_err(|err| format!("保存高亮规则失败：{err}"))?;
    manager.set_highlight_rules(&rules)
}

#[tauri::command]
pub fn highlight_texts(
    texts: Vec<String>,
    manager: State<'_, SessionManager>,
) -> Result<Vec<OwnedHighlightedLine>, String> {
    manager.highlight_texts(&texts)
}

#[tauri::command]
pub fn load_auto_replies() -> Vec<AutoReplyRule> {
    settings::load_auto_replies()
}

#[tauri::command]
pub fn save_auto_replies(
    rules: Vec<AutoReplyRule>,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    settings::save_auto_replies(&rules).map_err(|err| format!("保存自动应答规则失败：{err}"))?;
    manager.set_auto_reply_rules(rules)
}

#[tauri::command]
pub fn load_sequences() -> Vec<CommandSequence> {
    settings::load_sequences()
}

#[tauri::command]
pub fn save_sequences(sequences: Vec<CommandSequence>) -> Result<(), String> {
    settings::save_sequences(&sequences).map_err(|err| format!("保存指令序列失败：{err}"))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelLayoutUpdate {
    pub left_panel: Option<String>,
    pub left_width: u32,
    pub right_panel: Option<String>,
    pub right_width: u32,
    pub composer_open: bool,
    pub composer_height: u32,
    pub plotter_open: bool,
    pub plotter_height: u32,
}

#[tauri::command]
pub fn load_layout(layout: State<'_, Mutex<WorkbenchLayout>>) -> WorkbenchLayout {
    layout
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_else(|_| settings::load_layout())
}

#[tauri::command]
pub fn save_panel_layout(
    panel: PanelLayoutUpdate,
    layout: State<'_, Mutex<WorkbenchLayout>>,
) -> Result<(), String> {
    let snapshot = {
        let mut guard = layout.lock().map_err(|_| "布局状态锁异常")?;
        guard.left_panel = panel.left_panel;
        guard.left_width = panel.left_width;
        guard.right_panel = panel.right_panel;
        guard.right_width = panel.right_width;
        guard.composer_open = panel.composer_open;
        guard.composer_height = panel.composer_height;
        guard.plotter_open = panel.plotter_open;
        guard.plotter_height = panel.plotter_height;
        *guard = guard.clone().clamped();
        guard.clone()
    };
    settings::save_layout(&snapshot).map_err(|err| format!("保存工作区布局失败：{err}"))
}

#[tauri::command]
pub fn connect_session(
    session_id: String,
    generation: u64,
    config: ConnectConfig,
    on_event: Channel<SessionBatch>,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    let _ = manager.set_session_encoding(&session_id, config.text_encoding);
    manager.connect(
        session_id,
        generation,
        Config {
            port: config.port,
            baud: config.baud,
            bits: config.bits,
            stop: config.stop,
            parity: config.parity,
            flow: config.flow,
            frame_mode: config.frame_mode,
            frame_timeout_ms: config.frame_timeout_ms,
        },
        config.preserve_log,
        config.auto_reconnect,
        TauriChannelSink(on_event),
    )
}

#[tauri::command]
pub fn set_session_auto_reconnect(
    session_id: String,
    enabled: bool,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.set_session_auto_reconnect(&session_id, enabled)
}

#[tauri::command]
pub fn disconnect_session(
    session_id: String,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.disconnect(&session_id)
}

#[tauri::command]
pub fn close_session(session_id: String, manager: State<'_, SessionManager>) -> Result<(), String> {
    manager.remove_session(&session_id)
}

#[tauri::command]
pub fn preview_payload(
    input: String,
    mode: char,
    checksum: char,
    ending: usize,
    header_hex: Option<String>,
    footer_hex: Option<String>,
    escape_text: Option<bool>,
) -> Result<Vec<u8>, String> {
    codec::encode_with_options(
        &input,
        mode,
        checksum,
        ending,
        header_hex.as_deref().unwrap_or(""),
        footer_hex.as_deref().unwrap_or(""),
        escape_text.unwrap_or(false),
    )
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn send_payload(
    session_id: String,
    input: String,
    mode: char,
    checksum: char,
    ending: usize,
    header_hex: Option<String>,
    footer_hex: Option<String>,
    escape_text: Option<bool>,
    manager: State<'_, SessionManager>,
) -> Result<usize, String> {
    let bytes = codec::encode_with_options(
        &input,
        mode,
        checksum,
        ending,
        header_hex.as_deref().unwrap_or(""),
        footer_hex.as_deref().unwrap_or(""),
        escape_text.unwrap_or(false),
    )?;
    let len = bytes.len();
    manager.send(&session_id, bytes)?;
    Ok(len)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn start_auto_send(
    session_id: String,
    input: String,
    mode: char,
    checksum: char,
    ending: usize,
    header_hex: Option<String>,
    footer_hex: Option<String>,
    escape_text: Option<bool>,
    interval_ms: u64,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    let bytes = codec::encode_with_options(
        &input,
        mode,
        checksum,
        ending,
        header_hex.as_deref().unwrap_or(""),
        footer_hex.as_deref().unwrap_or(""),
        escape_text.unwrap_or(false),
    )?;
    manager.start_auto_send(&session_id, bytes, interval_ms)
}

#[tauri::command]
pub fn stop_auto_send(
    session_id: String,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.stop_auto_send(&session_id)
}

#[tauri::command]
pub fn inspect_bytes(bytes: Vec<u8>) -> ByteInspection {
    highlight::inspect_bytes(&bytes)
}

#[tauri::command]
pub fn validate_match_pattern(mode: String, pattern: String) -> Result<(), String> {
    rx_stream::validate_match_pattern(&mode, &pattern)
}

#[tauri::command]
pub fn validate_highlight_pattern(pattern: String, is_regex: bool) -> Result<(), String> {
    highlight::validate_highlight_pattern(&pattern, is_regex)
}

#[tauri::command]
pub fn set_modem_line(
    session_id: String,
    line: String,
    enabled: bool,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    match line.as_str() {
        "DTR" => manager.set_line(&session_id, true, enabled),
        "RTS" => manager.set_line(&session_id, false, enabled),
        _ => Err(format!("不支持的控制线：{line}")),
    }
}

#[tauri::command]
pub fn set_framing(
    session_id: String,
    mode: char,
    timeout_ms: u64,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.set_framing(&session_id, mode, timeout_ms)
}

#[tauri::command]
pub fn send_file(
    session_id: String,
    path: String,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.send_file(&session_id, PathBuf::from(path))
}

#[tauri::command]
pub fn cancel_file(session_id: String, manager: State<'_, SessionManager>) -> Result<(), String> {
    manager.cancel_file(&session_id)
}

#[tauri::command]
pub fn start_capture(
    session_id: String,
    path: String,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.start_capture(&session_id, PathBuf::from(path))
}

#[tauri::command]
pub fn stop_capture(session_id: String, manager: State<'_, SessionManager>) -> Result<(), String> {
    manager.stop_capture(&session_id)
}

#[tauri::command]
pub fn clear_session_log(
    session_id: String,
    manager: State<'_, SessionManager>,
) -> Result<u64, String> {
    manager.clear_log(&session_id)
}

#[tauri::command]
pub fn configure_plotter(
    session_id: String,
    enabled: bool,
    protocol: PlotProtocol,
    manager: State<'_, SessionManager>,
) -> Result<PlotterSnapshot, String> {
    manager.configure_plotter(&session_id, enabled, protocol)
}

#[tauri::command]
pub fn clear_plotter(
    session_id: String,
    manager: State<'_, SessionManager>,
) -> Result<u64, String> {
    manager.clear_plotter(&session_id)
}

#[tauri::command]
pub fn export_plotter_csv(
    session_id: String,
    path: String,
    manager: State<'_, SessionManager>,
) -> Result<usize, String> {
    let csv = manager.plotter_csv(&session_id)?;
    let bytes = csv.into_bytes();
    let len = bytes.len();
    std::fs::write(&path, bytes).map_err(|err| format!("导出波形 CSV 失败：{err}"))?;
    Ok(len)
}

#[tauri::command]
pub fn set_session_encoding(
    session_id: String,
    encoding: TextEncoding,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.set_session_encoding(&session_id, encoding)
}

#[tauri::command]
pub fn set_session_auto_reply(
    session_id: String,
    enabled: bool,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.set_session_auto_reply(&session_id, enabled)
}

#[tauri::command]
pub fn reset_auto_reply_hits(
    session_id: String,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.reset_auto_reply_hits(&session_id)
}

#[tauri::command]
pub fn start_sequence(
    session_id: String,
    sequence: CommandSequence,
    manager: State<'_, SessionManager>,
) -> Result<(), String> {
    manager.start_sequence(&session_id, sequence)
}

#[tauri::command]
pub fn stop_sequence(session_id: String, manager: State<'_, SessionManager>) -> Result<(), String> {
    manager.stop_sequence(&session_id)
}

#[tauri::command]
pub fn load_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|err| format!("无法载入 UTF-8 文本文件：{err}"))
}

#[tauri::command]
pub fn save_text_file(path: String, contents: String) -> Result<usize, String> {
    let bytes = contents.into_bytes();
    let len = bytes.len();
    std::fs::write(&path, bytes).map_err(|err| format!("导出文本文件失败：{err}"))?;
    Ok(len)
}

#[tauri::command]
pub fn get_log_snapshot(
    session_id: String,
    mode: char,
    show_time: bool,
    manager: State<'_, SessionManager>,
) -> Result<String, String> {
    manager.with_log(&session_id, |log| log.snapshot(mode, show_time))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn export_log(
    session_id: String,
    path: String,
    mode: char,
    show_time: bool,
    rx_only: bool,
    raw_binary: bool,
    encoding: Option<TextEncoding>,
    manager: State<'_, SessionManager>,
) -> Result<usize, String> {
    let encoding = encoding.unwrap_or(TextEncoding::Utf8);
    let data = manager.with_log(&session_id, |log| {
        if raw_binary {
            log.received_bytes()
        } else if rx_only {
            log.received_snapshot_with_encoding(mode, show_time, encoding)
                .into_bytes()
        } else {
            log.snapshot_with_encoding(mode, show_time, encoding)
                .into_bytes()
        }
    })?;
    let len = data.len();
    std::fs::write(&path, data).map_err(|err| format!("导出文件失败：{err}"))?;
    Ok(len)
}

use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub port: String,
    pub baud: String,
    pub bits: String,
    pub stop: String,
    pub parity: char,
    pub flow: char,
    pub send_mode: char,
    pub checksum: char,
    pub view_mode: char,
    pub text_encoding: String,
    pub ending: usize,
    pub follow: bool,
    pub show_time: bool,
    pub auto_reconnect: bool,
    pub interval_ms: u64,
    pub frame_mode: char,
    pub frame_timeout_ms: u64,
    pub frame_header: String,
    pub frame_footer: String,
    pub escape_text: bool,
    pub presets: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: String::new(),
            baud: "115200".into(),
            bits: "8".into(),
            stop: "1".into(),
            parity: 'N',
            flow: 'N',
            send_mode: 'T',
            checksum: 'N',
            view_mode: 'T',
            text_encoding: "utf-8".into(),
            ending: 1,
            follow: true,
            show_time: true,
            auto_reconnect: true,
            interval_ms: 500,
            frame_mode: 'I',
            frame_timeout_ms: 20,
            frame_header: String::new(),
            frame_footer: String::new(),
            escape_text: false,
            presets: vec![String::new(); 8],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandPreset {
    pub id: String,
    pub group: String,
    pub name: String,
    pub payload: String,
    pub mode: char,
    pub checksum: char,
    pub ending: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightRule {
    pub id: String,
    pub pattern: String,
    pub is_regex: bool,
    pub color: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoReplyRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub match_mode: String,
    pub match_pattern: String,
    pub reply_payload: String,
    pub reply_mode: char,
    pub reply_checksum: char,
    pub reply_ending: usize,
    pub delay_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceStep {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub payload: String,
    pub mode: char,
    pub checksum: char,
    pub ending: usize,
    pub delay_ms: u64,
    pub expect_mode: String,
    pub expect_pattern: String,
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandSequence {
    pub id: String,
    pub name: String,
    pub loops: u32,
    pub stop_on_fail: bool,
    pub steps: Vec<SequenceStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchLayout {
    pub left_panel: Option<String>,
    pub left_width: u32,
    pub right_panel: Option<String>,
    pub right_width: u32,
    pub composer_open: bool,
    pub composer_height: u32,
    pub plotter_open: bool,
    pub plotter_height: u32,
    pub window_width: Option<u32>,
    pub window_height: Option<u32>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_maximized: bool,
}

impl Default for WorkbenchLayout {
    fn default() -> Self {
        Self {
            left_panel: Some("ports".into()),
            left_width: 292,
            right_panel: None,
            right_width: 308,
            composer_open: true,
            composer_height: 186,
            plotter_open: false,
            plotter_height: 240,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_maximized: false,
        }
    }
}

impl WorkbenchLayout {
    pub fn clamped(mut self) -> Self {
        self.left_width = self.left_width.clamp(210, 440);
        self.right_width = self.right_width.clamp(220, 460);
        self.composer_height = self.composer_height.clamp(116, 360);
        self.plotter_height = self.plotter_height.clamp(150, 480);
        if let Some(ref p) = self.left_panel
            && !matches!(
                p.as_str(),
                "ports" | "commands" | "transfer" | "autoreply" | "sequence"
            )
        {
            self.left_panel = Some("ports".into());
        }
        if let Some(ref p) = self.right_panel
            && p != "inspector"
        {
            self.right_panel = None;
        }
        self
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(contents) = read_config_file("settings.ini") else {
            return settings;
        };
        for line in contents.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if let Some(slot) = key
                .strip_prefix("preset_")
                .and_then(|slot| slot.parse::<usize>().ok())
                .filter(|slot| *slot < 8)
            {
                if let Some(preset) = decode_preset(value) {
                    settings.presets[slot] = preset;
                }
                continue;
            }
            match key {
                "port" if !value.is_empty() && value != "模拟回环" => {
                    settings.port = value.into()
                }
                "baud" if value.parse::<u32>().is_ok_and(|n| n > 0) => settings.baud = value.into(),
                "bits" if matches!(value, "5" | "6" | "7" | "8") => settings.bits = value.into(),
                "stop" if matches!(value, "1" | "2") => settings.stop = value.into(),
                "parity" if matches!(value, "N" | "O" | "E") => {
                    settings.parity = value.chars().next().unwrap()
                }
                "flow" if matches!(value, "N" | "H" | "S") => {
                    settings.flow = value.chars().next().unwrap()
                }
                "send_mode" if matches!(value, "T" | "H" | "D") => {
                    settings.send_mode = value.chars().next().unwrap()
                }
                "hex_send" => settings.send_mode = if value == "true" { 'H' } else { 'T' },
                "checksum"
                    if matches!(
                        value,
                        "N" | "X" | "S" | "L" | "8" | "C" | "M" | "K" | "k" | "3" | "4"
                    ) =>
                {
                    settings.checksum = value.chars().next().unwrap()
                }
                "view_mode" if matches!(value, "T" | "H" | "S" | "D") => {
                    settings.view_mode = value.chars().next().unwrap()
                }
                "text_encoding" if matches!(value, "utf-8" | "gb18030") => {
                    settings.text_encoding = value.into()
                }
                "hex_view" => settings.view_mode = if value == "true" { 'H' } else { 'T' },
                "ending" if value.parse::<usize>().is_ok_and(|n| n < 4) => {
                    settings.ending = value.parse().unwrap()
                }
                "follow" => settings.follow = value == "true",
                "show_time" => settings.show_time = value == "true",
                "auto_reconnect" => settings.auto_reconnect = value == "true",
                "interval_ms" if parse_interval(value).is_some() => {
                    settings.interval_ms = value.parse().unwrap()
                }
                "frame_mode" if matches!(value, "I" | "N" | "R") => {
                    settings.frame_mode = value.chars().next().unwrap()
                }
                "frame_timeout_ms" if value.parse::<u64>().is_ok_and(|n| n <= 5000) => {
                    settings.frame_timeout_ms = value.parse().unwrap()
                }
                "frame_header" => settings.frame_header = value.into(),
                "frame_footer" => settings.frame_footer = value.into(),
                "escape_text" => settings.escape_text = value == "true",
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        let path = settings_path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
        let parent = path.parent().expect("settings path has a parent");
        fs::create_dir_all(parent)?;
        let mut contents = format!(
            "port={}\nbaud={}\nbits={}\nstop={}\nparity={}\nflow={}\nsend_mode={}\nchecksum={}\nview_mode={}\ntext_encoding={}\nending={}\nfollow={}\nshow_time={}\nauto_reconnect={}\ninterval_ms={}\nframe_mode={}\nframe_timeout_ms={}\nframe_header={}\nframe_footer={}\nescape_text={}\n",
            self.port,
            self.baud,
            self.bits,
            self.stop,
            self.parity,
            self.flow,
            self.send_mode,
            self.checksum,
            self.view_mode,
            self.text_encoding,
            self.ending,
            self.follow,
            self.show_time,
            self.auto_reconnect,
            self.interval_ms,
            self.frame_mode,
            self.frame_timeout_ms,
            self.frame_header,
            self.frame_footer,
            self.escape_text,
        );
        for (slot, preset) in self.presets.iter().take(8).enumerate() {
            contents.push_str(&format!("preset_{slot}={}", encode_preset(preset)));
            contents.push('\n');
        }
        fs::write(path, contents)
    }
}

pub fn load_commands() -> Vec<CommandPreset> {
    let Some(contents) = read_config_file("commands.json") else {
        return default_commands();
    };
    serde_json::from_str(&contents).unwrap_or_else(|_| default_commands())
}

pub fn save_commands(commands: &[CommandPreset]) -> io::Result<()> {
    let path = commands_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let parent = path.parent().expect("commands path has a parent");
    fs::create_dir_all(parent)?;
    let data = serde_json::to_string_pretty(commands).map_err(io::Error::other)?;
    fs::write(path, data)
}

pub fn load_highlights() -> Vec<HighlightRule> {
    let Some(contents) = read_config_file("highlights.json") else {
        return default_highlights();
    };
    serde_json::from_str(&contents)
        .map(sanitize_highlights)
        .unwrap_or_else(|_| default_highlights())
}

fn sanitize_highlights(rules: Vec<HighlightRule>) -> Vec<HighlightRule> {
    rules
        .into_iter()
        .filter(|rule| {
            !rule.id.trim().is_empty()
                && !rule.pattern.trim().is_empty()
                && matches!(
                    rule.color.as_str(),
                    "red" | "amber" | "green" | "blue" | "purple"
                )
        })
        .collect()
}

pub fn save_highlights(rules: &[HighlightRule]) -> io::Result<()> {
    let path = highlights_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let parent = path.parent().expect("highlights path has a parent");
    fs::create_dir_all(parent)?;
    let data = serde_json::to_string_pretty(rules).map_err(io::Error::other)?;
    fs::write(path, data)
}

pub fn load_auto_replies() -> Vec<AutoReplyRule> {
    let Some(contents) = read_config_file("autoreply.json") else {
        return default_auto_replies();
    };
    serde_json::from_str(&contents).unwrap_or_else(|_| default_auto_replies())
}

pub fn save_auto_replies(rules: &[AutoReplyRule]) -> io::Result<()> {
    let path = auto_replies_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let parent = path.parent().expect("auto_replies path has a parent");
    fs::create_dir_all(parent)?;
    let data = serde_json::to_string_pretty(rules).map_err(io::Error::other)?;
    fs::write(path, data)
}

pub fn load_sequences() -> Vec<CommandSequence> {
    let Some(contents) = read_config_file("sequences.json") else {
        return default_sequences();
    };
    serde_json::from_str(&contents).unwrap_or_else(|_| default_sequences())
}

pub fn save_sequences(sequences: &[CommandSequence]) -> io::Result<()> {
    let path = sequences_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let parent = path.parent().expect("sequences path has a parent");
    fs::create_dir_all(parent)?;
    let data = serde_json::to_string_pretty(sequences).map_err(io::Error::other)?;
    fs::write(path, data)
}

pub fn load_layout() -> WorkbenchLayout {
    let Some(contents) = read_config_file("layout.json") else {
        return WorkbenchLayout::default();
    };
    serde_json::from_str::<WorkbenchLayout>(&contents)
        .map(WorkbenchLayout::clamped)
        .unwrap_or_default()
}

pub fn save_layout(layout: &WorkbenchLayout) -> io::Result<()> {
    let path = layout_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let parent = path.parent().expect("layout path has a parent");
    fs::create_dir_all(parent)?;
    let data = serde_json::to_string_pretty(layout).map_err(io::Error::other)?;
    fs::write(path, data)
}

pub fn default_sequences() -> Vec<CommandSequence> {
    vec![CommandSequence {
        id: "seq-loopback-selfcheck".into(),
        name: "串口回环自检流".into(),
        loops: 3,
        stop_on_fail: true,
        steps: vec![
            SequenceStep {
                id: "step-1".into(),
                name: "文本握手校验".into(),
                enabled: true,
                payload: "AT+CHECK".into(),
                mode: 'T',
                checksum: 'N',
                ending: 1,
                delay_ms: 150,
                expect_mode: "text".into(),
                expect_pattern: "AT+CHECK".into(),
                timeout_ms: 1000,
            },
            SequenceStep {
                id: "step-2".into(),
                name: "Modbus 帧回环校验".into(),
                enabled: true,
                payload: "01 03 00 00 00 0A".into(),
                mode: 'H',
                checksum: 'C',
                ending: 0,
                delay_ms: 150,
                expect_mode: "hex".into(),
                expect_pattern: "01 03 00 00 00 0A C5 CD".into(),
                timeout_ms: 1000,
            },
        ],
    }]
}

pub fn default_auto_replies() -> Vec<AutoReplyRule> {
    vec![
        AutoReplyRule {
            id: "ar-at-ok".into(),
            name: "AT 握手回复 OK".into(),
            enabled: true,
            match_mode: "text".into(),
            match_pattern: "AT".into(),
            reply_payload: "OK".into(),
            reply_mode: 'T',
            reply_checksum: 'N',
            reply_ending: 1,
            delay_ms: 10,
        },
        AutoReplyRule {
            id: "ar-modbus-03".into(),
            name: "Modbus 03 模拟从站回复".into(),
            enabled: false,
            match_mode: "hex".into(),
            match_pattern: "01 03".into(),
            reply_payload: "01 03 02 00 64".into(),
            reply_mode: 'H',
            reply_checksum: 'C',
            reply_ending: 0,
            delay_ms: 15,
        },
    ]
}

pub fn default_highlights() -> Vec<HighlightRule> {
    vec![
        HighlightRule {
            id: "hl-error".into(),
            pattern: r"\b(ERROR|FAIL|FAILED|FATAL|ERR)\b".into(),
            is_regex: true,
            color: "red".into(),
            enabled: true,
        },
        HighlightRule {
            id: "hl-warn".into(),
            pattern: r"\b(WARN|WARNING|TIMEOUT)\b".into(),
            is_regex: true,
            color: "amber".into(),
            enabled: true,
        },
        HighlightRule {
            id: "hl-ok".into(),
            pattern: r"\b(OK|PASS|SUCCESS|READY)\b".into(),
            is_regex: true,
            color: "green".into(),
            enabled: true,
        },
    ]
}

fn default_commands() -> Vec<CommandPreset> {
    vec![
        CommandPreset {
            id: "cmd-at-ping".into(),
            group: "AT 调试".into(),
            name: "AT 握手测试".into(),
            payload: "AT".into(),
            mode: 'T',
            checksum: 'N',
            ending: 1,
        },
        CommandPreset {
            id: "cmd-at-ver".into(),
            group: "AT 调试".into(),
            name: "查询固件版本".into(),
            payload: "AT+GMR".into(),
            mode: 'T',
            checksum: 'N',
            ending: 1,
        },
        CommandPreset {
            id: "cmd-modbus-read".into(),
            group: "Modbus RTU".into(),
            name: "读保持寄存器 (0x03)".into(),
            payload: "01 03 00 00 00 0A".into(),
            mode: 'H',
            checksum: 'C',
            ending: 0,
        },
    ]
}

pub fn parse_interval(value: &str) -> Option<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|interval| (1..=3_600_000).contains(interval))
}

fn encode_preset(preset: &str) -> String {
    let mut encoded = String::with_capacity(preset.len() * 2);
    for byte in preset.bytes() {
        use std::fmt::Write as _;
        write!(encoded, "{byte:02X}").unwrap();
    }
    encoded
}

fn decode_preset(encoded: &str) -> Option<String> {
    if !encoded.len().is_multiple_of(2) || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&encoded[index..index + 2], 16).unwrap())
        .collect::<Vec<_>>();
    String::from_utf8(bytes).ok()
}

fn config_dir() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .or_else(|| env::var_os("LOCALAPPDATA"))
        .map(|root| PathBuf::from(root).join("SerialIDEA"))
}

fn legacy_config_dir() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .or_else(|| env::var_os("LOCALAPPDATA"))
        .map(|root| PathBuf::from(root).join("ComTester"))
}

fn read_config_file(filename: &str) -> Option<String> {
    if let Some(dir) = config_dir()
        && let Ok(contents) = fs::read_to_string(dir.join(filename))
    {
        return Some(contents);
    }
    legacy_config_dir().and_then(|dir| fs::read_to_string(dir.join(filename)).ok())
}

fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("settings.ini"))
}

fn commands_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("commands.json"))
}

fn highlights_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("highlights.json"))
}

fn auto_replies_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("autoreply.json"))
}

fn sequences_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("sequences.json"))
}

fn layout_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("layout.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_accepts_one_millisecond_through_one_hour() {
        assert_eq!(parse_interval("1"), Some(1));
        assert_eq!(parse_interval("3600000"), Some(3_600_000));
        for invalid in ["0", "3600001", "-5", "1.5", "x"] {
            assert_eq!(parse_interval(invalid), None);
        }
    }

    #[test]
    fn invalid_highlight_entries_are_ignored() {
        let rules = sanitize_highlights(vec![
            HighlightRule {
                id: "valid".into(),
                pattern: "ERROR".into(),
                is_regex: false,
                color: "red".into(),
                enabled: true,
            },
            HighlightRule {
                id: "bad-color".into(),
                pattern: "WARN".into(),
                is_regex: false,
                color: "orange".into(),
                enabled: true,
            },
            HighlightRule {
                id: "empty-pattern".into(),
                pattern: " ".into(),
                is_regex: false,
                color: "green".into(),
                enabled: true,
            },
        ]);

        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].id, "valid");
    }

    #[test]
    fn preset_encoding_round_trips_utf8_and_newlines() {
        let preset = "发送\r\n你好=1";
        assert_eq!(
            decode_preset(&encode_preset(preset)).as_deref(),
            Some(preset)
        );
        assert_eq!(decode_preset("0"), None);
        assert_eq!(decode_preset("GG"), None);
        assert_eq!(decode_preset("FF"), None);
    }

    #[test]
    fn workbench_layout_clamps_bounds_and_unknown_panels() {
        let clamped = WorkbenchLayout {
            left_panel: Some("unknown".into()),
            left_width: 9999,
            right_panel: Some("bad".into()),
            right_width: 50,
            composer_open: true,
            composer_height: 10,
            plotter_open: true,
            plotter_height: 2000,
            ..WorkbenchLayout::default()
        }
        .clamped();
        assert_eq!(clamped.left_panel.as_deref(), Some("ports"));
        assert_eq!(clamped.left_width, 440);
        assert_eq!(clamped.right_panel, None);
        assert_eq!(clamped.right_width, 220);
        assert_eq!(clamped.composer_height, 116);
        assert_eq!(clamped.plotter_height, 480);
    }
}

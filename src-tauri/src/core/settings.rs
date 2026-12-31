use crate::core::codec;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

const MAX_CONFIG_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CONFIG_ITEMS: usize = 512;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
const MAX_PATTERN_CHARS: usize = 4096;
const MAX_REGEX_REPEAT: usize = 128;
const MAX_REGEX_REPEAT_BUDGET: usize = 128;
const MAX_ID_BYTES: usize = 128;
const MAX_NAME_CHARS: usize = 256;
const MAX_PRESET_BYTES: usize = 64 * 1024;
const MAX_SEQUENCE_STEPS: usize = 256;
const MAX_SEQUENCE_LOOPS: u32 = 9999;
const MAX_AUTO_REPLY_DELAY_MS: u64 = 10_000;
const MAX_SEQUENCE_DELAY_MS: u64 = 3_600_000;
const MAX_SEQUENCE_TIMEOUT_MS: u64 = 3_600_000;
const SETTINGS_FORMAT_VERSION: u64 = 1;
const SETTINGS_REQUIRED_INI_KEYS: [&str; 27] = [
    "baud",
    "bits",
    "stop",
    "parity",
    "flow",
    "checksum",
    "text_encoding",
    "ending",
    "follow",
    "show_time",
    "auto_reconnect",
    "interval_ms",
    "frame_mode",
    "frame_timeout_ms",
    "frame_header",
    "frame_footer",
    "escape_text",
    "send_mode",
    "view_mode",
    "preset_0",
    "preset_1",
    "preset_2",
    "preset_3",
    "preset_4",
    "preset_5",
    "preset_6",
    "preset_7",
];

struct Sanitized<T> {
    items: Vec<T>,
    // True when entries or field semantics were changed in a way that should
    // not replace a known-good backup candidate.
    lossy: bool,
}

static CONFIG_WRITE_LOCK: Mutex<()> = Mutex::new(());
static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

enum IniInspection {
    Complete(Settings),
    LegacyPartial(Settings, usize),
    Invalid,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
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
        self.window_width = self.window_width.map(|width| width.clamp(960, 16_384));
        self.window_height = self.window_height.map(|height| height.clamp(620, 16_384));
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
        let mut legacy: Option<(usize, Settings)> = None;
        for contents in read_config_contents("settings.ini") {
            match inspect_settings_ini(&contents) {
                IniInspection::Complete(settings) => return settings,
                IniInspection::LegacyPartial(settings, score) => {
                    if legacy.as_ref().is_none_or(|(best, _)| score > *best) {
                        legacy = Some((score, settings));
                    }
                }
                IniInspection::Invalid => {}
            }
        }
        legacy.map(|(_, settings)| settings).unwrap_or_default()
    }

    fn parse_ini(contents: &str) -> (Self, usize) {
        let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
        let mut settings = Self::default();
        let mut recognized = 0usize;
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
                    recognized += 1;
                }
                continue;
            }
            match key {
                "port" => {
                    settings.port = normalize_port(value);
                    if !settings.port.is_empty() {
                        recognized += 1;
                    }
                }
                "baud" if value.parse::<u32>().is_ok_and(|n| n > 0) => {
                    settings.baud = value.into();
                    recognized += 1;
                }
                "bits" if matches!(value, "5" | "6" | "7" | "8") => {
                    settings.bits = value.into();
                    recognized += 1;
                }
                "stop" if matches!(value, "1" | "2") => {
                    settings.stop = value.into();
                    recognized += 1;
                }
                "parity" if matches!(value, "N" | "O" | "E") => {
                    settings.parity = value.chars().next().unwrap();
                    recognized += 1;
                }
                "flow" if matches!(value, "N" | "H" | "S") => {
                    settings.flow = value.chars().next().unwrap();
                    recognized += 1;
                }
                "send_mode" if matches!(value, "T" | "H" | "D") => {
                    settings.send_mode = value.chars().next().unwrap();
                    recognized += 1;
                }
                "hex_send" if parse_bool(value).is_some() => {
                    settings.send_mode = if parse_bool(value) == Some(true) {
                        'H'
                    } else {
                        'T'
                    };
                    recognized += 1;
                }
                "checksum"
                    if matches!(
                        value,
                        "N" | "X" | "S" | "L" | "8" | "C" | "M" | "K" | "k" | "3" | "4"
                    ) =>
                {
                    settings.checksum = value.chars().next().unwrap();
                    recognized += 1;
                }
                "view_mode" if matches!(value, "T" | "H" | "S" | "D") => {
                    settings.view_mode = value.chars().next().unwrap();
                    recognized += 1;
                }
                "text_encoding" if matches!(value, "utf-8" | "gb18030") => {
                    settings.text_encoding = value.into();
                    recognized += 1;
                }
                "hex_view" if parse_bool(value).is_some() => {
                    settings.view_mode = if parse_bool(value) == Some(true) {
                        'H'
                    } else {
                        'T'
                    };
                    recognized += 1;
                }
                "ending" if value.parse::<usize>().is_ok_and(|n| n < 4) => {
                    settings.ending = value.parse().unwrap();
                    recognized += 1;
                }
                "follow" if parse_bool(value).is_some() => {
                    settings.follow = parse_bool(value).unwrap();
                    recognized += 1;
                }
                "show_time" if parse_bool(value).is_some() => {
                    settings.show_time = parse_bool(value).unwrap();
                    recognized += 1;
                }
                "auto_reconnect" if parse_bool(value).is_some() => {
                    settings.auto_reconnect = parse_bool(value).unwrap();
                    recognized += 1;
                }
                "interval_ms" if parse_interval(value).is_some() => {
                    settings.interval_ms = value.parse().unwrap();
                    recognized += 1;
                }
                "frame_mode" if matches!(value, "I" | "N" | "R") => {
                    settings.frame_mode = value.chars().next().unwrap();
                    recognized += 1;
                }
                "frame_timeout_ms" if value.parse::<u64>().is_ok_and(|n| n <= 5000) => {
                    settings.frame_timeout_ms = value.parse().unwrap();
                    recognized += 1;
                }
                "frame_header" if is_valid_hex_field(value) => {
                    settings.frame_header = normalize_hex_field(value);
                    recognized += 1;
                }
                "frame_footer" if is_valid_hex_field(value) => {
                    settings.frame_footer = normalize_hex_field(value);
                    recognized += 1;
                }
                "escape_text" if parse_bool(value).is_some() => {
                    settings.escape_text = parse_bool(value).unwrap();
                    recognized += 1;
                }
                "schema_version"
                    if value
                        .parse::<u64>()
                        .is_ok_and(|version| version == SETTINGS_FORMAT_VERSION) =>
                {
                    recognized += 1;
                }
                _ => {}
            }
        }
        (settings, recognized)
    }

    pub fn normalized(mut self) -> Self {
        let defaults = Self::default();
        self.port = truncate_string(normalize_port(&self.port), MAX_NAME_CHARS);
        if !self.baud.parse::<u32>().is_ok_and(|baud| baud > 0) {
            self.baud = defaults.baud;
        }
        if !matches!(self.bits.as_str(), "5" | "6" | "7" | "8") {
            self.bits = defaults.bits;
        }
        if !matches!(self.stop.as_str(), "1" | "2") {
            self.stop = defaults.stop;
        }
        if !matches!(self.parity, 'N' | 'O' | 'E') {
            self.parity = defaults.parity;
        }
        if !matches!(self.flow, 'N' | 'H' | 'S') {
            self.flow = defaults.flow;
        }
        if !valid_data_mode(self.send_mode) {
            self.send_mode = defaults.send_mode;
        }
        if !valid_checksum(self.checksum) {
            self.checksum = defaults.checksum;
        }
        if !valid_view_mode(self.view_mode) {
            self.view_mode = defaults.view_mode;
        }
        if !matches!(self.text_encoding.as_str(), "utf-8" | "gb18030") {
            self.text_encoding = defaults.text_encoding;
        }
        if self.ending >= 4 {
            self.ending = defaults.ending;
        }
        if !(1..=3_600_000).contains(&self.interval_ms) {
            self.interval_ms = defaults.interval_ms;
        }
        if !matches!(self.frame_mode, 'I' | 'N' | 'R') {
            self.frame_mode = defaults.frame_mode;
        }
        self.frame_timeout_ms = self.frame_timeout_ms.min(5000);
        self.frame_header = normalize_hex_field(&self.frame_header);
        self.frame_footer = normalize_hex_field(&self.frame_footer);

        self.presets.truncate(8);
        while self.presets.len() < 8 {
            self.presets.push(String::new());
        }
        for preset in &mut self.presets {
            truncate_utf8(preset, MAX_PRESET_BYTES);
        }
        self
    }

    pub fn save(&self) -> io::Result<()> {
        let settings = self.clone().normalized();
        let mut original = self.clone();
        if is_valid_hex_field(&original.frame_header) {
            original.frame_header = normalize_hex_field(&original.frame_header);
        }
        if is_valid_hex_field(&original.frame_footer) {
            original.frame_footer = normalize_hex_field(&original.frame_footer);
        }
        while original.presets.len() < 8 {
            original.presets.push(String::new());
        }
        ensure_unchanged("设置", &original, &settings)?;
        let path = settings_path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
        let contents = render_ini(&settings, true);
        ensure_config_size(contents.len())?;
        atomic_write_config(&path, contents.as_bytes(), |existing| {
            std::str::from_utf8(existing).is_ok_and(settings_ini_is_complete)
        })
    }
}

pub fn load_commands() -> Vec<CommandPreset> {
    load_json_vec("commands.json", sanitize_commands, default_commands)
}

fn sanitize_commands(commands: Vec<CommandPreset>) -> Sanitized<CommandPreset> {
    let input_len = commands.len();
    let mut lossy = input_len > MAX_CONFIG_ITEMS;
    let mut ids = HashSet::new();
    let items = commands
        .into_iter()
        .take(MAX_CONFIG_ITEMS)
        .filter_map(|mut command| {
            command.id = single_line(command.id.trim());
            if command.id.is_empty() || command.id.len() > MAX_ID_BYTES || ids.contains(&command.id)
            {
                return None;
            }
            let (group, group_truncated) =
                limit_string(single_line(command.group.trim()), MAX_NAME_CHARS);
            lossy |= group_truncated;
            command.group = group;
            if command.group.is_empty() {
                command.group = "未分组".into();
            }
            let (name, name_truncated) =
                limit_string(single_line(command.name.trim()), MAX_NAME_CHARS);
            lossy |= name_truncated;
            command.name = name;
            if command.name.is_empty()
                || command.payload.trim().is_empty()
                || command.payload.len() > MAX_PAYLOAD_BYTES
                || !valid_wire_payload(
                    &command.payload,
                    command.mode,
                    command.checksum,
                    command.ending,
                )
            {
                return None;
            }
            ids.insert(command.id.clone());
            Some(command)
        })
        .collect::<Vec<_>>();
    Sanitized {
        lossy: lossy || items.len() < input_len,
        items,
    }
}

pub fn save_commands(commands: &[CommandPreset]) -> io::Result<()> {
    save_json_config(commands_path(), commands, sanitize_commands)
}

pub fn load_highlights() -> Vec<HighlightRule> {
    load_json_vec("highlights.json", sanitize_highlights, default_highlights)
}

fn sanitize_highlights(rules: Vec<HighlightRule>) -> Sanitized<HighlightRule> {
    let input_len = rules.len();
    let mut lossy = input_len > MAX_CONFIG_ITEMS;
    let mut ids = HashSet::new();
    let items = rules
        .into_iter()
        .take(MAX_CONFIG_ITEMS)
        .filter_map(|mut rule| {
            rule.id = single_line(rule.id.trim());
            let (pattern, pattern_truncated) = limit_string(rule.pattern, MAX_PATTERN_CHARS);
            lossy |= pattern_truncated;
            rule.pattern = pattern;
            if rule.id.is_empty()
                || rule.id.len() > MAX_ID_BYTES
                || rule.pattern.trim().is_empty()
                || ids.contains(&rule.id)
                || !matches!(
                    rule.color.as_str(),
                    "red" | "amber" | "green" | "blue" | "purple"
                )
            {
                return None;
            }
            if pattern_truncated || (rule.is_regex && !valid_regex(&rule.pattern)) {
                rule.enabled = false;
            }
            ids.insert(rule.id.clone());
            Some(rule)
        })
        .collect::<Vec<_>>();
    Sanitized {
        lossy: lossy || items.len() < input_len,
        items,
    }
}

pub fn save_highlights(rules: &[HighlightRule]) -> io::Result<()> {
    save_json_config(highlights_path(), rules, sanitize_highlights)
}

pub fn load_auto_replies() -> Vec<AutoReplyRule> {
    load_json_vec(
        "autoreply.json",
        sanitize_auto_replies,
        default_auto_replies,
    )
}

fn sanitize_auto_replies(rules: Vec<AutoReplyRule>) -> Sanitized<AutoReplyRule> {
    let input_len = rules.len();
    let mut lossy = input_len > MAX_CONFIG_ITEMS;
    let mut ids = HashSet::new();
    let items = rules
        .into_iter()
        .take(MAX_CONFIG_ITEMS)
        .filter_map(|mut rule| {
            rule.id = single_line(rule.id.trim());
            if rule.id.is_empty() || rule.id.len() > MAX_ID_BYTES || ids.contains(&rule.id) {
                return None;
            }
            let (name, name_truncated) =
                limit_string(single_line(rule.name.trim()), MAX_NAME_CHARS);
            lossy |= name_truncated;
            rule.name = name;
            if rule.name.is_empty() {
                rule.name = "自动应答".into();
            }
            let (pattern, pattern_truncated) = limit_string(rule.match_pattern, MAX_PATTERN_CHARS);
            lossy |= pattern_truncated;
            rule.match_pattern = pattern;
            if rule.match_pattern.trim().is_empty()
                || rule.reply_payload.trim().is_empty()
                || rule.reply_payload.len() > MAX_PAYLOAD_BYTES
            {
                return None;
            }
            if pattern_truncated
                || !valid_match_mode(&rule.match_mode)
                || (rule.match_mode == "hex"
                    && codec::parse_hex_bytes(&rule.match_pattern, "invalid").is_err())
                || (rule.match_mode == "regex" && !valid_regex(&rule.match_pattern))
                || !valid_wire_payload(
                    &rule.reply_payload,
                    rule.reply_mode,
                    rule.reply_checksum,
                    rule.reply_ending,
                )
            {
                rule.enabled = false;
            }
            if rule.delay_ms > MAX_AUTO_REPLY_DELAY_MS {
                lossy = true;
                rule.delay_ms = MAX_AUTO_REPLY_DELAY_MS;
            }
            ids.insert(rule.id.clone());
            Some(rule)
        })
        .collect::<Vec<_>>();
    Sanitized {
        lossy: lossy || items.len() < input_len,
        items,
    }
}

pub fn save_auto_replies(rules: &[AutoReplyRule]) -> io::Result<()> {
    save_json_config(auto_replies_path(), rules, sanitize_auto_replies)
}

pub fn load_sequences() -> Vec<CommandSequence> {
    load_json_vec("sequences.json", sanitize_sequences, default_sequences)
}

fn sanitize_sequences(sequences: Vec<CommandSequence>) -> Sanitized<CommandSequence> {
    let input_len = sequences.len();
    let mut lossy = input_len > MAX_CONFIG_ITEMS;
    let mut sequence_ids = HashSet::new();
    let items = sequences
        .into_iter()
        .take(MAX_CONFIG_ITEMS)
        .filter_map(|mut sequence| {
            sequence.id = single_line(sequence.id.trim());
            if sequence.id.is_empty()
                || sequence.id.len() > MAX_ID_BYTES
                || sequence_ids.contains(&sequence.id)
            {
                return None;
            }
            let (name, name_truncated) =
                limit_string(single_line(sequence.name.trim()), MAX_NAME_CHARS);
            lossy |= name_truncated;
            sequence.name = name;
            if sequence.name.is_empty() {
                sequence.name = "测试序列".into();
            }
            if sequence.loops > MAX_SEQUENCE_LOOPS {
                lossy = true;
                sequence.loops = MAX_SEQUENCE_LOOPS;
            }
            let input_steps = sequence.steps.len();
            sequence.steps.truncate(MAX_SEQUENCE_STEPS);

            let mut step_ids = HashSet::new();
            sequence.steps = sequence
                .steps
                .into_iter()
                .filter_map(|mut step| {
                    step.id = single_line(step.id.trim());
                    if step.id.is_empty()
                        || step.id.len() > MAX_ID_BYTES
                        || step_ids.contains(&step.id)
                    {
                        return None;
                    }
                    let (name, name_truncated) =
                        limit_string(single_line(step.name.trim()), MAX_NAME_CHARS);
                    lossy |= name_truncated;
                    step.name = name;
                    if step.name.is_empty() {
                        step.name = "步骤".into();
                    }
                    if step.payload.trim().is_empty()
                        || step.payload.len() > MAX_PAYLOAD_BYTES
                        || !valid_wire_payload(&step.payload, step.mode, step.checksum, step.ending)
                    {
                        step.enabled = false;
                    }
                    if step.delay_ms > MAX_SEQUENCE_DELAY_MS {
                        lossy = true;
                        step.delay_ms = MAX_SEQUENCE_DELAY_MS;
                    }
                    if !valid_match_mode(&step.expect_mode) {
                        step.enabled = false;
                    }
                    let (pattern, pattern_truncated) =
                        limit_string(step.expect_pattern, MAX_PATTERN_CHARS);
                    lossy |= pattern_truncated;
                    step.expect_pattern = pattern;
                    let has_expect = !step.expect_pattern.is_empty();
                    if has_expect && step.expect_pattern.trim().is_empty() {
                        lossy = true;
                        step.enabled = false;
                    } else if pattern_truncated {
                        step.enabled = false;
                    }
                    if has_expect
                        && step.expect_mode == "hex"
                        && codec::parse_hex_bytes(&step.expect_pattern, "invalid").is_err()
                    {
                        step.enabled = false;
                    }
                    if has_expect
                        && step.expect_mode == "regex"
                        && !valid_regex(&step.expect_pattern)
                    {
                        step.enabled = false;
                    }
                    let timeout = step.timeout_ms.clamp(50, MAX_SEQUENCE_TIMEOUT_MS);
                    if timeout != step.timeout_ms {
                        lossy = true;
                    }
                    step.timeout_ms = timeout;
                    step_ids.insert(step.id.clone());
                    Some(step)
                })
                .collect();
            if sequence.steps.len() < input_steps {
                lossy = true;
            }
            sequence_ids.insert(sequence.id.clone());
            Some(sequence)
        })
        .collect::<Vec<_>>();
    lossy |= items.len() < input_len;
    Sanitized { items, lossy }
}

pub fn save_sequences(sequences: &[CommandSequence]) -> io::Result<()> {
    save_json_config(sequences_path(), sequences, sanitize_sequences)
}

fn load_json_vec<T>(
    filename: &str,
    sanitize: fn(Vec<T>) -> Sanitized<T>,
    defaults: fn() -> Vec<T>,
) -> Vec<T>
where
    T: DeserializeOwned,
{
    parse_json_vec_contents(read_config_contents(filename), sanitize, defaults)
}

fn parse_json_vec_contents<T>(
    contents: Vec<String>,
    sanitize: fn(Vec<T>) -> Sanitized<T>,
    defaults: fn() -> Vec<T>,
) -> Vec<T>
where
    T: DeserializeOwned,
{
    let mut lossy_fallback = None;
    for text in contents {
        if let Ok(items) = serde_json::from_str::<Vec<T>>(&text) {
            let sanitized = sanitize(items);
            if !sanitized.lossy {
                // Same-length repairs (for example disabling an unsupported
                // regex) are safe migrations and win immediately.
                return sanitized.items;
            }
            // A document with lost entries or field semantics may be a
            // damaged primary. Keep it only as a last resort and try the next
            // backup candidate.
            lossy_fallback.get_or_insert(sanitized.items);
        }
    }
    lossy_fallback.unwrap_or_else(defaults)
}

fn save_json_config<T: Clone + Serialize + DeserializeOwned>(
    path: Option<PathBuf>,
    value: &[T],
    sanitize: fn(Vec<T>) -> Sanitized<T>,
) -> io::Result<()> {
    let path =
        path.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let sanitized = sanitize(value.to_vec()).items;
    ensure_unchanged("配置", value, &sanitized)?;
    let data = serde_json::to_vec_pretty(&sanitized).map_err(io::Error::other)?;
    ensure_config_size(data.len())?;
    atomic_write_config(&path, &data, |existing| {
        normalized_json_matches(existing, sanitize)
    })
}

pub fn load_layout() -> WorkbenchLayout {
    for contents in read_config_contents("layout.json") {
        if let Some(layout) = parse_layout_contents(&contents) {
            return layout;
        }
    }
    WorkbenchLayout::default()
}

fn parse_layout_contents(contents: &str) -> Option<WorkbenchLayout> {
    serde_json::from_str::<WorkbenchLayout>(contents)
        .ok()
        .map(WorkbenchLayout::clamped)
}

pub fn save_layout(layout: &WorkbenchLayout) -> io::Result<()> {
    let path = layout_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
    let clamped = layout.clone().clamped();
    ensure_unchanged("工作区布局", layout, &clamped)?;
    let data = serde_json::to_vec_pretty(&clamped).map_err(io::Error::other)?;
    ensure_config_size(data.len())?;
    atomic_write_config(&path, &data, |existing| {
        std::str::from_utf8(existing)
            .is_ok_and(|contents| parse_layout_contents(contents).is_some())
    })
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

fn valid_data_mode(mode: char) -> bool {
    matches!(mode, 'T' | 'H' | 'D')
}

fn valid_wire_payload(input: &str, mode: char, checksum: char, ending: usize) -> bool {
    valid_data_mode(mode)
        && valid_checksum(checksum)
        && ending < 4
        && codec::encode(input, mode, checksum, ending).is_ok()
}

fn valid_view_mode(mode: char) -> bool {
    matches!(mode, 'T' | 'H' | 'S' | 'D')
}

fn valid_checksum(checksum: char) -> bool {
    matches!(
        checksum,
        'N' | 'X' | 'S' | 'L' | '8' | 'C' | 'M' | 'K' | 'k' | '3' | '4'
    )
}

fn valid_match_mode(mode: &str) -> bool {
    matches!(mode, "text" | "hex" | "regex")
}

fn supported_regex_subset(pattern: &str) -> bool {
    let chars: Vec<char> = pattern.chars().collect();
    let mut in_class = false;
    let mut class_has_content = false;
    let mut class_after_caret = false;
    let mut repeat_budget = 0usize;
    let mut index = 0usize;

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' {
            let Some(escaped) = chars.get(index + 1).copied() else {
                return false;
            };
            if escaped.is_ascii_digit() || matches!(escaped, 'Q' | 'E' | 'p' | 'P') {
                return false;
            }
            if matches!(escaped, 'b' | 'B') && chars.get(index + 2) == Some(&'{') {
                return false;
            }
            if in_class {
                class_has_content = true;
                class_after_caret = false;
            }
            index += 2;
            continue;
        }

        if in_class {
            if !class_has_content && !class_after_caret && ch == '^' {
                class_after_caret = true;
                index += 1;
                continue;
            }
            if ch == ']' && class_has_content {
                in_class = false;
                class_has_content = false;
                class_after_caret = false;
                index += 1;
                continue;
            }
            if ch == '[' {
                return false;
            }
            if matches!(
                (ch, chars.get(index + 1).copied()),
                ('&', Some('&')) | ('-', Some('-')) | ('~', Some('~'))
            ) {
                return false;
            }
            class_has_content = true;
            class_after_caret = false;
            index += 1;
            continue;
        }

        if ch == '[' {
            in_class = true;
            class_has_content = false;
            class_after_caret = false;
            index += 1;
            continue;
        }
        if !in_class && ch == '{' {
            let mut cursor = index + 1;
            let min_start = cursor;
            while chars
                .get(cursor)
                .is_some_and(|character| character.is_ascii_digit())
            {
                cursor += 1;
            }
            if cursor > min_start {
                let min = chars[min_start..cursor]
                    .iter()
                    .collect::<String>()
                    .parse::<usize>()
                    .unwrap_or(usize::MAX);
                let mut max = min;
                let mut has_max = false;
                if chars.get(cursor) == Some(&',') {
                    cursor += 1;
                    let max_start = cursor;
                    while chars
                        .get(cursor)
                        .is_some_and(|character| character.is_ascii_digit())
                    {
                        cursor += 1;
                    }
                    if cursor > max_start {
                        max = chars[max_start..cursor]
                            .iter()
                            .collect::<String>()
                            .parse::<usize>()
                            .unwrap_or(usize::MAX);
                        has_max = true;
                    }
                }
                if chars.get(cursor) == Some(&'}') {
                    if min > MAX_REGEX_REPEAT || (has_max && max > MAX_REGEX_REPEAT) {
                        return false;
                    }
                    repeat_budget = repeat_budget.saturating_add(if has_max { max } else { min });
                    if repeat_budget > MAX_REGEX_REPEAT_BUDGET {
                        return false;
                    }
                }
            }
        }
        if !in_class
            && ch == '('
            && chars.get(index + 1) == Some(&'?')
            && chars
                .get(index + 2)
                .is_some_and(|flag| matches!(flag, 'i' | 'm' | 's' | 'U' | 'x' | '-'))
        {
            return false;
        }
        index += 1;
    }
    true
}

fn valid_regex(pattern: &str) -> bool {
    pattern.len() <= MAX_PATTERN_CHARS
        && supported_regex_subset(pattern)
        && regex::RegexBuilder::new(pattern)
            .case_insensitive(true)
            .size_limit(256 * 1024)
            .build()
            .is_ok()
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn ensure_config_size(actual: usize) -> io::Result<()> {
    if actual <= MAX_CONFIG_FILE_BYTES as usize {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "配置序列化后为 {actual} 字节，超过 {} 字节上限，已拒绝保存",
            MAX_CONFIG_FILE_BYTES
        ),
    ))
}

fn ensure_unchanged<T: Serialize + ?Sized, U: Serialize + ?Sized>(
    label: &str,
    original: &T,
    normalized: &U,
) -> io::Result<()> {
    let original = serde_json::to_value(original).map_err(io::Error::other)?;
    let normalized = serde_json::to_value(normalized).map_err(io::Error::other)?;
    if original == normalized {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{label}包含非法、重复或超限字段，已拒绝保存"),
    ))
}

fn normalized_json_matches<T: DeserializeOwned + Serialize>(
    existing: &[u8],
    sanitize: fn(Vec<T>) -> Sanitized<T>,
) -> bool {
    let Ok(items) = serde_json::from_slice::<Vec<T>>(existing) else {
        return false;
    };
    // Loading and backup promotion use the same migration rule: in-place
    // repairs keep the document as a valid backup, while dropped or truncated
    // entries do not.
    !sanitize(items).lossy
}

fn canonical_settings_ini_key(key: &str) -> Option<String> {
    if let Some(slot) = key
        .strip_prefix("preset_")
        .and_then(|slot| slot.parse::<usize>().ok())
        .filter(|slot| *slot < 8)
    {
        return Some(format!("preset_{slot}"));
    }
    let group = match key {
        "port" | "schema_version" => key,
        "send_mode" | "hex_send" => "send_mode",
        "view_mode" | "hex_view" => "view_mode",
        key if SETTINGS_REQUIRED_INI_KEYS.contains(&key) => key,
        _ => return None,
    };
    Some(group.into())
}

fn inspect_settings_ini(contents: &str) -> IniInspection {
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let (settings, _) = Settings::parse_ini(contents);
    let mut seen = HashSet::new();
    let mut recognized_required = HashSet::new();
    let mut recognized_any = 0usize;
    let mut version_seen = false;

    for line in contents.lines() {
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let Some(group) = canonical_settings_ini_key(key) else {
            continue;
        };
        if !seen.insert(group.clone()) {
            return IniInspection::Invalid;
        }
        let (_, recognized) = Settings::parse_ini(line);
        if group == "schema_version" {
            if recognized != 1 {
                return IniInspection::Invalid;
            }
            version_seen = true;
            recognized_any += 1;
            continue;
        }
        if group == "port" {
            recognized_any += usize::from(recognized == 1);
            continue;
        }
        if recognized != 1 {
            return IniInspection::Invalid;
        }
        recognized_any += 1;
        if SETTINGS_REQUIRED_INI_KEYS.contains(&group.as_str()) {
            recognized_required.insert(group);
        }
    }

    if settings.clone().normalized() != settings {
        return IniInspection::Invalid;
    }
    if SETTINGS_REQUIRED_INI_KEYS
        .iter()
        .all(|key| recognized_required.contains(*key))
    {
        IniInspection::Complete(settings)
    } else if !version_seen && recognized_any > 0 {
        IniInspection::LegacyPartial(settings, recognized_any)
    } else {
        IniInspection::Invalid
    }
}

fn settings_ini_is_complete(contents: &str) -> bool {
    matches!(inspect_settings_ini(contents), IniInspection::Complete(_))
}

fn render_ini(settings: &Settings, include_version: bool) -> String {
    let mut contents = format!(
        "port={}\nbaud={}\nbits={}\nstop={}\nparity={}\nflow={}\nsend_mode={}\nchecksum={}\nview_mode={}\ntext_encoding={}\nending={}\nfollow={}\nshow_time={}\nauto_reconnect={}\ninterval_ms={}\nframe_mode={}\nframe_timeout_ms={}\nframe_header={}\nframe_footer={}\nescape_text={}\n",
        settings.port,
        settings.baud,
        settings.bits,
        settings.stop,
        settings.parity,
        settings.flow,
        settings.send_mode,
        settings.checksum,
        settings.view_mode,
        settings.text_encoding,
        settings.ending,
        settings.follow,
        settings.show_time,
        settings.auto_reconnect,
        settings.interval_ms,
        settings.frame_mode,
        settings.frame_timeout_ms,
        settings.frame_header,
        settings.frame_footer,
        settings.escape_text,
    );
    for (slot, preset) in settings.presets.iter().enumerate() {
        contents.push_str(&format!("preset_{slot}={}", encode_preset(preset)));
        contents.push('\n');
    }
    if include_version {
        contents.push_str(&format!("schema_version={SETTINGS_FORMAT_VERSION}\n"));
    }
    contents
}

fn normalize_port(value: &str) -> String {
    let value = single_line(value);
    if value == "模拟回环" {
        String::new()
    } else {
        value
    }
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n'))
        .collect()
}

fn truncate_utf8(value: &mut String, max_bytes: usize) {
    if value.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

fn truncate_string(mut value: String, max_bytes: usize) -> String {
    truncate_utf8(&mut value, max_bytes);
    value
}

fn limit_string(value: String, max_bytes: usize) -> (String, bool) {
    let truncated = value.len() > max_bytes;
    (truncate_string(value, max_bytes), truncated)
}

fn normalize_hex_field(value: &str) -> String {
    let digits: String = value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .to_uppercase();
    if digits.is_empty() {
        return String::new();
    }
    if codec::parse_hex_bytes(&digits, "invalid").is_err() {
        return String::new();
    }
    digits
        .as_bytes()
        .chunks(2)
        .map(|pair| std::str::from_utf8(pair).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_valid_hex_field(value: &str) -> bool {
    let digits: String = value.chars().filter(|ch| !ch.is_whitespace()).collect();
    digits.is_empty()
        || (digits.len().is_multiple_of(2) && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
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

fn config_dirs() -> Vec<PathBuf> {
    [config_dir(), legacy_config_dir()]
        .into_iter()
        .flatten()
        .collect()
}

fn read_config_contents(filename: &str) -> Vec<String> {
    let backup_name = format!("{filename}.bak");
    let mut contents = Vec::new();
    for dir in config_dirs() {
        for name in [filename, backup_name.as_str()] {
            let path = dir.join(name);
            if fs::metadata(&path).is_ok_and(|metadata| metadata.len() <= MAX_CONFIG_FILE_BYTES)
                && let Ok(text) = fs::read_to_string(path)
            {
                contents.push(text);
            }
        }
    }
    contents
}

fn atomic_write_config(
    path: &Path,
    data: &[u8],
    current_is_valid: impl FnOnce(&[u8]) -> bool,
) -> io::Result<()> {
    let _guard = CONFIG_WRITE_LOCK
        .lock()
        .map_err(|_| io::Error::other("配置写入锁异常"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let backup = path.with_file_name(format!(
        "{}.bak",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    let had_primary = path.exists();
    if had_primary {
        let existing = fs::read(path)?;
        if existing.len() as u64 <= MAX_CONFIG_FILE_BYTES && current_is_valid(&existing) {
            atomic_replace_bytes(&backup, &existing)?;
        }
    }

    atomic_replace_bytes(path, data)?;
    if !had_primary && backup.exists() {
        // The new primary is durable before the stale backup is removed. A
        // crash here leaves two valid copies rather than deleting the only one.
        let _ = fs::remove_file(backup);
    }
    Ok(())
}

fn atomic_replace_bytes(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = unique_temp_path(path);
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        file.write_all(data)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        replace_file(&temp, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn unique_temp_path(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let sequence = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), sequence))
}

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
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
    fn invalid_primary_json_falls_back_to_next_candidate() {
        let valid = r#"[{"id":"ok","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":1}]"#;
        let parsed = parse_json_vec_contents(
            vec!["{broken".into(), valid.into()],
            sanitize_commands,
            default_commands,
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "ok");
    }

    #[test]
    fn lossy_json_field_changes_fall_back_to_the_next_candidate() {
        let long_pattern = "A".repeat(MAX_PATTERN_CHARS + 1);
        let damaged = serde_json::to_string(&vec![HighlightRule {
            id: "long".into(),
            pattern: long_pattern,
            is_regex: false,
            color: "red".into(),
            enabled: true,
        }])
        .unwrap();
        let damaged_bytes = damaged.as_bytes().to_vec();
        let backup = serde_json::to_string(&vec![HighlightRule {
            id: "backup".into(),
            pattern: "OK".into(),
            is_regex: false,
            color: "green".into(),
            enabled: true,
        }])
        .unwrap();
        let parsed = parse_json_vec_contents(
            vec![damaged, backup],
            sanitize_highlights,
            default_highlights,
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "backup");
        assert!(!normalized_json_matches(
            &damaged_bytes,
            sanitize_highlights
        ));

        let whitespace_expectation = sanitize_sequences(vec![CommandSequence {
            id: "seq".into(),
            name: "seq".into(),
            loops: 1,
            stop_on_fail: true,
            steps: vec![SequenceStep {
                id: "step".into(),
                name: "step".into(),
                enabled: true,
                payload: "AT".into(),
                mode: 'T',
                checksum: 'N',
                ending: 0,
                delay_ms: 0,
                expect_mode: "text".into(),
                expect_pattern: "   ".into(),
                timeout_ms: 1000,
            }],
        }]);
        assert!(whitespace_expectation.lossy);
        assert!(!whitespace_expectation.items[0].steps[0].enabled);
        assert_eq!(
            whitespace_expectation.items[0].steps[0].expect_pattern,
            "   "
        );

        let no_expectation = vec![CommandSequence {
            id: "seq-fire-and-wait".into(),
            name: "delay-only".into(),
            loops: 1,
            stop_on_fail: true,
            steps: vec![SequenceStep {
                id: "step-1".into(),
                name: "send-only".into(),
                enabled: true,
                payload: "AT+RST".into(),
                mode: 'T',
                checksum: 'N',
                ending: 1,
                delay_ms: 500,
                expect_mode: "text".into(),
                expect_pattern: String::new(),
                timeout_ms: 1000,
            }],
        }];
        let sanitized_no_expect = sanitize_sequences(no_expectation.clone());
        assert!(!sanitized_no_expect.lossy);
        assert!(sanitized_no_expect.items[0].steps[0].enabled);
        assert!(ensure_unchanged("配置", &no_expectation, &sanitized_no_expect.items).is_ok());
    }

    #[test]
    fn item_loss_json_migrations_fall_back_to_the_next_candidate() {
        let damaged = r#"[{"id":"bad","group":"g","name":"n","payload":"","mode":"T","checksum":"N","ending":0}]"#;
        let valid = r#"[{"id":"ok","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":0}]"#;
        let parsed = parse_json_vec_contents(
            vec![damaged.into(), valid.into()],
            sanitize_commands,
            default_commands,
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "ok");

        let too_many_steps = (0..=MAX_SEQUENCE_STEPS)
            .map(|index| format!(
                r#"{{"id":"step-{index}","name":"s","enabled":true,"payload":"AT","mode":"T","checksum":"N","ending":0,"delayMs":0,"expectMode":"text","expectPattern":"AT","timeoutMs":1000}}"#
            ))
            .collect::<Vec<_>>()
            .join(",");
        let truncated = format!(
            r#"[{{"id":"seq","name":"seq","loops":1,"stopOnFail":true,"steps":[{too_many_steps}]}}]"#
        );
        let backup = r#"[{"id":"backup","name":"backup","loops":1,"stopOnFail":true,"steps":[]}]"#;
        let parsed = parse_json_vec_contents(
            vec![truncated, backup.into()],
            sanitize_sequences,
            default_sequences,
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "backup");
    }

    #[test]
    fn complete_ini_with_an_invalid_required_value_is_not_promoted() {
        let canonical = render_ini(&Settings::default(), true);
        assert!(settings_ini_is_complete(&canonical));
        assert!(!settings_ini_is_complete(
            &canonical.replace("baud=115200", "baud=x")
        ));
        assert!(!settings_ini_is_complete(
            &canonical.replace("schema_version=1", "schema_version=2")
        ));
        assert!(!settings_ini_is_complete(&format!(
            "{canonical}schema_version=1\n"
        )));
        let with_port = format!(
            "port=COM1\n{}",
            canonical.strip_prefix("port=\n").unwrap_or(&canonical)
        );
        assert!(settings_ini_is_complete(&with_port));
        assert!(!settings_ini_is_complete(
            &with_port.replace("baud=", "port=COM2\nbaud=")
        ));
        assert!(!settings_ini_is_complete(
            &with_port.replace("send_mode=T", "send_mode=T\nhex_send=true")
        ));
    }

    #[test]
    fn safe_json_migrations_are_accepted() {
        let legacy =
            r#"[{"id":"bad","pattern":"(?=OK)","isRegex":true,"color":"red","enabled":true}]"#;
        let parsed =
            parse_json_vec_contents(vec![legacy.into()], sanitize_highlights, default_highlights);
        assert_eq!(parsed.len(), 1);
        assert!(!parsed[0].enabled);
    }

    #[test]
    fn config_save_rejects_semantic_changes_and_oversized_files() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("serialidea-config-validation-test-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("commands.json");

        let changed = vec![CommandPreset {
            id: " changed ".into(),
            group: " group ".into(),
            name: " name ".into(),
            payload: "AT".into(),
            mode: 'T',
            checksum: 'N',
            ending: 0,
        }];
        let error = save_json_config(Some(path.clone()), &changed, sanitize_commands).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!path.exists());

        let oversized = (0..65)
            .map(|index| CommandPreset {
                id: format!("command-{index}"),
                group: "group".into(),
                name: "name".into(),
                payload: "A".repeat(MAX_PAYLOAD_BYTES),
                mode: 'T',
                checksum: 'N',
                ending: 0,
            })
            .collect::<Vec<_>>();
        let error =
            save_json_config(Some(path.clone()), &oversized, sanitize_commands).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("超过"));
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_backup_validation_rejects_lossy_documents_and_accepts_safe_migrations() {
        let valid = br#"[{"id":"ok","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":0}]"#;
        let normalized = br#"[{"id":" ok ","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":0}]"#;
        let duplicate = br#"[{"id":"ok","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":0},{"id":"ok","group":"g","name":"n","payload":"AT","mode":"T","checksum":"N","ending":0}]"#;
        let legacy_regex =
            br#"[{"id":"bad","pattern":"(?=OK)","isRegex":true,"color":"red","enabled":true}]"#;
        assert!(normalized_json_matches(valid, sanitize_commands));
        assert!(normalized_json_matches(normalized, sanitize_commands));
        assert!(!normalized_json_matches(duplicate, sanitize_commands));
        assert!(normalized_json_matches(legacy_regex, sanitize_highlights));
    }
    #[test]
    fn ini_field_truncation_and_invalid_versions_are_not_complete() {
        let long_port = Settings {
            port: "P".repeat(MAX_NAME_CHARS + 1),
            ..Settings::default()
        };
        assert!(!settings_ini_is_complete(&render_ini(&long_port, true)));
        assert!(matches!(
            inspect_settings_ini(&render_ini(&long_port, true)),
            IniInspection::Invalid
        ));

        let long_preset = Settings {
            presets: {
                let mut presets = vec![String::new(); 8];
                presets[0] = "A".repeat(MAX_PRESET_BYTES + 1);
                presets
            },
            ..Settings::default()
        };
        assert!(!settings_ini_is_complete(&render_ini(&long_preset, true)));

        let canonical = render_ini(&Settings::default(), true);
        assert!(matches!(
            inspect_settings_ini("baud=115200\n"),
            IniInspection::LegacyPartial(..)
        ));
        assert!(matches!(
            inspect_settings_ini(&canonical.replace("schema_version=1", "schema_version=2")),
            IniInspection::Invalid
        ));
        let with_port = canonical.replace("port=\n", "port=COM1\n");
        assert!(matches!(
            inspect_settings_ini(&format!("{with_port}port=COM2\n")),
            IniInspection::Invalid
        ));
        let duplicate_preset = canonical.replace("preset_0=\n", "preset_00=41\n") + "preset_0=42\n";
        assert!(matches!(
            inspect_settings_ini(&duplicate_preset),
            IniInspection::Invalid
        ));
    }

    #[test]
    fn loopback_port_is_normalized_consistently_and_empty_port_is_not_a_field() {
        let loopback = Settings {
            port: "模拟回环".into(),
            ..Settings::default()
        };
        let normalized = loopback.clone().normalized();
        assert_eq!(normalized.port, "");
        assert!(ensure_unchanged("设置", &loopback, &normalized).is_err());
        assert!(settings_ini_is_complete(&render_ini(&loopback, true)));
        assert!(matches!(
            inspect_settings_ini("port=\n"),
            IniInspection::Invalid
        ));

        let candidates = [
            inspect_settings_ini("port=\n"),
            inspect_settings_ini("baud=9600\n"),
            inspect_settings_ini("baud=9600\nport=COM7\n"),
        ];
        let best = candidates
            .into_iter()
            .filter_map(|inspection| match inspection {
                IniInspection::LegacyPartial(settings, score) => Some((score, settings)),
                _ => None,
            })
            .max_by_key(|(score, _)| *score)
            .map(|(_, settings)| settings)
            .unwrap();
        assert_eq!(best.baud, "9600");
        assert_eq!(best.port, "COM7");
    }

    #[test]
    fn settings_backup_validation_requires_a_complete_version_marker() {
        let settings = Settings::default();
        assert!(settings_ini_is_complete(&render_ini(&settings, true)));
        assert!(settings_ini_is_complete(&render_ini(&settings, false)));
        assert!(settings_ini_is_complete(
            &render_ini(&settings, true).replace('\n', "\r\n")
        ));
        assert!(!settings_ini_is_complete("baud=115200\nschema_version=1\n"));
        assert!(!settings_ini_is_complete("baud=115200\n"));
        assert!(!settings_ini_is_complete("schema_version=2\n"));
    }

    #[test]
    fn settings_backup_validation_allows_comments_reordering_and_bom() {
        let canonical = render_ini(&Settings::default(), true);
        let mut lines: Vec<_> = canonical.lines().collect();
        lines.reverse();
        let reordered = format!("\u{feff}# user note\n{}\n", lines.join("\n"));
        assert!(settings_ini_is_complete(&reordered));
    }

    #[test]
    fn oversized_primary_is_not_promoted_to_backup() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("serialidea-oversized-backup-test-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, vec![b'x'; MAX_CONFIG_FILE_BYTES as usize + 1]).unwrap();

        atomic_write_config(&path, b"new", |_| true).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert!(!dir.join("config.json.bak").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn layout_parser_accepts_unknown_fields_and_clamps_known_values() {
        let mut value = serde_json::to_value(WorkbenchLayout::default()).unwrap();
        value["futureField"] = serde_json::Value::Bool(true);
        value["leftWidth"] = serde_json::Value::from(9999);
        let parsed = parse_layout_contents(&value.to_string()).unwrap();
        assert_eq!(parsed.left_width, 440);
    }

    #[test]
    fn settings_normalization_bounds_and_repairs_values() {
        let mut settings = Settings {
            baud: "0".into(),
            bits: "9".into(),
            frame_timeout_ms: 99_999,
            frame_header: "aa?55".into(),
            frame_footer: "0d 0a".into(),
            presets: (0..10).map(|index| index.to_string()).collect(),
            ..Settings::default()
        };
        settings = settings.normalized();

        assert_eq!(settings.baud, "115200");
        assert_eq!(settings.bits, "8");
        assert_eq!(settings.frame_timeout_ms, 5000);
        assert_eq!(settings.frame_header, "");
        assert_eq!(settings.frame_footer, "0D 0A");
        assert_eq!(settings.presets.len(), 8);
    }

    #[test]
    fn settings_parser_rejects_loose_enums_and_invalid_boolean_values() {
        let (settings, recognized) = Settings::parse_ini(
            "send_mode=HELLO\nchecksum=XX\nview_mode=text\nfollow=yes\nframe_footer=0\n",
        );
        assert_eq!(recognized, 0);
        assert_eq!(settings.send_mode, Settings::default().send_mode);
        assert_eq!(settings.checksum, Settings::default().checksum);
        assert_eq!(settings.view_mode, Settings::default().view_mode);
        assert_eq!(settings.follow, Settings::default().follow);
        assert_eq!(settings.frame_footer, "");

        let (settings, recognized) = Settings::parse_ini(
            "send_mode=H\nchecksum=C\nview_mode=S\nfollow=false\nframe_footer=0d 0a\n",
        );
        assert_eq!(recognized, 5);
        assert_eq!(settings.send_mode, 'H');
        assert_eq!(settings.checksum, 'C');
        assert_eq!(settings.view_mode, 'S');
        assert!(!settings.follow);
        assert_eq!(settings.frame_footer, "0D 0A");
    }

    #[test]
    fn command_validation_drops_duplicates_and_invalid_wire_fields() {
        let command = |id: &str, payload: &str, mode: char| CommandPreset {
            id: id.into(),
            group: " group ".into(),
            name: " command ".into(),
            payload: payload.into(),
            mode,
            checksum: 'N',
            ending: 0,
        };
        let commands = sanitize_commands(vec![
            command("one", "AT", '?'),
            command("one", "DUP", 'T'),
            command("two", "", 'H'),
            command("three", "01 03", 'H'),
            command("bad-hex", "01 0", 'H'),
        ]);

        assert_eq!(commands.items.len(), 2);
        assert_eq!(commands.items[0].id, "one");
        assert_eq!(commands.items[0].mode, 'T');
        assert_eq!(commands.items[0].group, "group");
        assert_eq!(commands.items[1].id, "three");
        assert_eq!(commands.items[1].mode, 'H');
    }

    #[test]
    fn auto_reply_validation_rejects_bad_hex_and_clamps_delay() {
        let rule = |id: &str, pattern: &str| AutoReplyRule {
            id: id.into(),
            name: " rule ".into(),
            enabled: true,
            match_mode: "hex".into(),
            match_pattern: pattern.into(),
            reply_payload: "OK".into(),
            reply_mode: '?',
            reply_checksum: '?',
            reply_ending: 8,
            delay_ms: 99_999,
        };
        let rules = sanitize_auto_replies(vec![rule("valid", "01 03"), rule("invalid", "01 0")]);

        assert_eq!(rules.items.len(), 2);
        assert_eq!(rules.items[0].name, "rule");
        assert_eq!(rules.items[0].reply_mode, '?');
        assert_eq!(rules.items[0].reply_checksum, '?');
        assert_eq!(rules.items[0].reply_ending, 8);
        assert!(!rules.items[0].enabled);
        assert_eq!(rules.items[0].delay_ms, MAX_AUTO_REPLY_DELAY_MS);
        assert!(!rules.items[1].enabled);
    }

    #[test]
    fn sequence_validation_bounds_steps_and_disables_invalid_expectation() {
        let sequences = sanitize_sequences(vec![CommandSequence {
            id: " seq ".into(),
            name: " sequence ".into(),
            loops: 99_999,
            stop_on_fail: true,
            steps: vec![
                SequenceStep {
                    id: "step".into(),
                    name: " step ".into(),
                    enabled: true,
                    payload: "01".into(),
                    mode: '?',
                    checksum: '?',
                    ending: 8,
                    delay_ms: u64::MAX,
                    expect_mode: "hex".into(),
                    expect_pattern: "0".into(),
                    timeout_ms: 1,
                },
                SequenceStep {
                    id: "step".into(),
                    name: "duplicate".into(),
                    enabled: true,
                    payload: "02".into(),
                    mode: 'H',
                    checksum: 'N',
                    ending: 0,
                    delay_ms: 0,
                    expect_mode: "text".into(),
                    expect_pattern: String::new(),
                    timeout_ms: 1000,
                },
            ],
        }]);

        assert_eq!(sequences.items.len(), 1);
        assert_eq!(sequences.items[0].id, "seq");
        assert_eq!(sequences.items[0].loops, MAX_SEQUENCE_LOOPS);
        assert_eq!(sequences.items[0].steps.len(), 1);
        let step = &sequences.items[0].steps[0];
        assert_eq!(step.mode, '?');
        assert_eq!(step.checksum, '?');
        assert_eq!(step.ending, 8);
        assert_eq!(step.delay_ms, MAX_SEQUENCE_DELAY_MS);
        assert_eq!(step.expect_pattern, "0");
        assert_eq!(step.timeout_ms, 50);
        assert!(!step.enabled);
    }

    #[test]
    fn atomic_config_write_replaces_file_and_keeps_last_good_backup() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("serialidea-config-test-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");

        atomic_write_config(&path, b"first", |_| true).unwrap();
        atomic_write_config(&path, b"second", |_| true).unwrap();
        atomic_write_config(&path, b"third", |_| true).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "third");
        assert_eq!(
            fs::read_to_string(dir.join("config.json.bak")).unwrap(),
            "second"
        );

        fs::write(&path, b"corrupted").unwrap();
        atomic_write_config(&path, b"fourth", |existing| existing == b"third").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "fourth");
        assert_eq!(
            fs::read_to_string(dir.join("config.json.bak")).unwrap(),
            "second"
        );
        fs::remove_dir_all(dir).unwrap();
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

        assert_eq!(rules.items.len(), 1);
        assert_eq!(rules.items[0].id, "valid");
    }

    #[test]
    fn malformed_regex_rules_are_preserved_but_disabled() {
        assert!(!valid_regex(r"(?<=TEMP=)\d+"));
        assert!(!valid_regex(r"\Qa.b\E"));
        assert!(!valid_regex(r"(?x)a b"));
        assert!(!valid_regex(r"\123"));
        assert!(!valid_regex(r"\B{start}"));
        assert!(!valid_regex(r"\p{L}"));
        assert!(!valid_regex("[a&&b]"));
        assert!(!valid_regex("a{1000}"));
        assert!(!valid_regex("(a){256}"));
        assert!(!valid_regex("a{1,256}b{1,256}"));
        assert!(!valid_regex("a{1,128}b{1,128}"));
        assert!(!valid_regex("[[a]&&[b]]"));
        assert!(!valid_regex("[]a&&b]"));
        assert!(!valid_regex("[^]a&&b]"));
        assert!(!valid_regex(&"中".repeat(1366)));
        assert!(!valid_regex("("));
        assert!(valid_regex(r"\bOK\b"));
        assert!(valid_regex(r"\w+"));
        assert!(valid_regex(r"\w+\s*=\s*\d+"));
        assert!(valid_regex(r"[\w.-]+=\d+"));
        assert!(valid_regex("[]a]"));
        assert!(valid_regex("[^]a]"));
        assert!(valid_regex("a{128}"));
        assert!(valid_regex("(a){128}"));

        let highlights = sanitize_highlights(vec![HighlightRule {
            id: "bad-regex".into(),
            pattern: "(".into(),
            is_regex: true,
            color: "red".into(),
            enabled: true,
        }]);
        assert_eq!(highlights.items.len(), 1);
        assert!(!highlights.items[0].enabled);

        let replies = sanitize_auto_replies(vec![AutoReplyRule {
            id: "bad-regex".into(),
            name: "bad".into(),
            enabled: true,
            match_mode: "regex".into(),
            match_pattern: "(".into(),
            reply_payload: "OK".into(),
            reply_mode: 'T',
            reply_checksum: 'N',
            reply_ending: 0,
            delay_ms: 0,
        }]);
        assert_eq!(replies.items.len(), 1);
        assert!(!replies.items[0].enabled);

        let sequences = sanitize_sequences(vec![CommandSequence {
            id: "seq".into(),
            name: "seq".into(),
            loops: 1,
            stop_on_fail: true,
            steps: vec![SequenceStep {
                id: "step".into(),
                name: "step".into(),
                enabled: true,
                payload: "AT".into(),
                mode: 'T',
                checksum: 'N',
                ending: 1,
                delay_ms: 0,
                expect_mode: "regex".into(),
                expect_pattern: "(".into(),
                timeout_ms: 1000,
            }],
        }]);
        assert_eq!(sequences.items.len(), 1);
        assert!(!sequences.items[0].steps[0].enabled);
    }

    #[test]
    fn successful_write_removes_stale_backup_when_primary_was_deleted() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("serialidea-stale-backup-test-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");

        atomic_write_config(&path, b"first", |_| true).unwrap();
        atomic_write_config(&path, b"second", |_| true).unwrap();
        assert!(dir.join("config.json.bak").exists());

        fs::remove_file(&path).unwrap();
        atomic_write_config(&path, b"third", |_| true).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "third");
        assert!(!dir.join("config.json.bak").exists());
        fs::remove_dir_all(dir).unwrap();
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

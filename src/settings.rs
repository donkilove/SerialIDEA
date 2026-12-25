use std::{env, fs, io, path::PathBuf};

#[derive(Clone)]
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
    pub ending: usize,
    pub follow: bool,
    pub show_time: bool,
    pub interval_ms: u64,
    pub presets: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: "模拟回环".into(),
            baud: "115200".into(),
            bits: "8".into(),
            stop: "1".into(),
            parity: 'N',
            flow: 'N',
            send_mode: 'T',
            checksum: 'N',
            view_mode: 'T',
            ending: 1,
            follow: true,
            show_time: true,
            interval_ms: 500,
            presets: vec![String::new(); 8],
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(path) = path() else {
            return settings;
        };
        let Ok(contents) = fs::read_to_string(path) else {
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
                "port" if !value.is_empty() => settings.port = value.into(),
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
                "checksum" if matches!(value, "N" | "X" | "S" | "C") => {
                    settings.checksum = value.chars().next().unwrap()
                }
                "view_mode" if matches!(value, "T" | "H" | "D") => {
                    settings.view_mode = value.chars().next().unwrap()
                }
                "hex_view" => settings.view_mode = if value == "true" { 'H' } else { 'T' },
                "ending" if value.parse::<usize>().is_ok_and(|n| n < 4) => {
                    settings.ending = value.parse().unwrap()
                }
                "follow" => settings.follow = value == "true",
                "show_time" => settings.show_time = value == "true",
                "interval_ms" if parse_interval(value).is_some() => {
                    settings.interval_ms = value.parse().unwrap()
                }
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Windows用户配置目录不可用"))?;
        let parent = path.parent().expect("settings path has a parent");
        fs::create_dir_all(parent)?;
        let mut contents = format!(
            "port={}\nbaud={}\nbits={}\nstop={}\nparity={}\nflow={}\nsend_mode={}\nchecksum={}\nview_mode={}\nending={}\nfollow={}\nshow_time={}\ninterval_ms={}\n",
            self.port,
            self.baud,
            self.bits,
            self.stop,
            self.parity,
            self.flow,
            self.send_mode,
            self.checksum,
            self.view_mode,
            self.ending,
            self.follow,
            self.show_time,
            self.interval_ms,
        );
        for (slot, preset) in self.presets.iter().take(8).enumerate() {
            contents.push_str(&format!("preset_{slot}={}", encode_preset(preset)));
            contents.push('\n');
        }
        fs::write(path, contents)
    }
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
}

fn path() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .or_else(|| env::var_os("LOCALAPPDATA"))
        .map(|root| PathBuf::from(root).join("ComTester").join("settings.ini"))
}

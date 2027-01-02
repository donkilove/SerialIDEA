use serialidea_core::{
    codec,
    rx_stream::{MAX_REGEX_PATTERN_BYTES, validate_match_pattern},
};
use serialidea_ui::{Editor, Model};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const STALE: &str = "项目已变更，请重新选择";

// Mirror the on-disk limits for the isolated simulator as well. The settings
// writer still validates the entire serialized document before atomic replace.
const MAX_ITEMS: usize = 512;
const MAX_NAME_BYTES: usize = 256;

pub(super) fn editor(m: &Model, fields: usize) -> Result<&Editor, String> {
    let e = m
        .editor
        .as_ref()
        .filter(|e| e.fields.len() == fields)
        .ok_or("请先打开对应的编辑器")?;
    if e.fields.iter().any(|field| field.is_composing()) {
        return Err("请先完成输入法组词".into());
    }
    Ok(e)
}

pub(super) fn item<T>(list: &[T], i: usize) -> Result<&T, String> {
    list.get(i).ok_or_else(|| STALE.into())
}

pub(super) fn remove<T>(list: &mut Vec<T>, i: usize) -> Result<(), String> {
    item(list, i)?;
    list.remove(i);
    Ok(())
}

pub(super) fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) -> Result<(), String> {
    item(list, from.max(to))?;
    if from != to {
        let value = list.remove(from);
        list.insert(to, value);
    }
    Ok(())
}

pub(super) fn id_for<T>(
    list: &[T],
    index: Option<usize>,
    kind: &str,
    id: impl Fn(&T) -> &String,
) -> Result<String, String> {
    if let Some(i) = index {
        return Ok(id(item(list, i)?).clone());
    }
    if list.len() >= MAX_ITEMS {
        return Err(format!("每个库最多保存 {MAX_ITEMS} 项"));
    }
    // Don't recycle a just-deleted ID while a completion or hit event may
    // still be in flight from another session.
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    loop {
        let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("rune-{kind}-{n}");
        if !list.iter().any(|v| id(v) == &candidate) {
            return Ok(candidate);
        }
    }
}

pub(super) fn upsert<T>(list: &mut Vec<T>, index: Option<usize>, value: T) {
    // id_for checked the index against this same candidate list.
    if let Some(i) = index {
        list[i] = value;
    } else {
        list.push(value);
    }
}

pub(super) fn name(input: &str, fallback: &str) -> Result<String, String> {
    let value = input.trim();
    let value = if value.is_empty() {
        fallback.trim()
    } else {
        value
    };
    if value.is_empty() {
        return Err("请输入指令名称".into());
    }
    if value.contains(['\r', '\n']) || value.len() > MAX_NAME_BYTES {
        return Err(format!(
            "名称和分组须为单行，最多 {MAX_NAME_BYTES} 个 UTF-8 字节"
        ));
    }
    Ok(value.into())
}

pub(super) fn number(e: &Editor, i: usize, label: &str, min: u64, max: u64) -> Result<u64, String> {
    e.value(i)
        .trim()
        .parse()
        .ok()
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| format!("{label}应为 {min} 至 {max} 范围内的整数"))
}

// Creation follows the legacy form's trim. Renaming an imported rule must
// not silently remove significant spaces, CR or LF from its wire data.
pub(super) fn content(e: &Editor, i: usize) -> String {
    let value = e.value(i);
    if e.index.is_some() {
        value
    } else {
        value.trim().into()
    }
}

pub(super) fn match_mode(e: &Editor) -> Result<&'static str, String> {
    Editor::MATCH_MODES
        .get(e.mode)
        .copied()
        .ok_or_else(|| "请选择匹配方式".into())
}

pub(super) fn pattern(mode: &str, input: &str) -> Result<(), String> {
    if input.len() > MAX_REGEX_PATTERN_BYTES {
        return Err(format!(
            "匹配条件最多 {MAX_REGEX_PATTERN_BYTES} 个 UTF-8 字节"
        ));
    }
    validate_match_pattern(mode, input)
}

pub(super) fn validate_wire(
    input: &str,
    (mode, checksum, ending): (char, char, usize),
) -> Result<(), String> {
    if !matches!(mode, 'T' | 'H' | 'D') || !"NXSL8CMKk34".contains(checksum) {
        return Err("请重新选择发送模式和校验方式".into());
    }
    if input.trim().is_empty() {
        return Err("请输入发送内容".into());
    }
    if input.len() > 64 * 1024 {
        return Err("保存的发送内容最多 64 KiB".into());
    }
    codec::encode(input, mode, checksum, ending).map(|_| ())
}

pub(super) fn wire(e: &Editor, input: &str) -> Result<(char, char, usize), String> {
    let config = e.wire.ok_or("请选择发送模式")?;
    validate_wire(input, config)?;
    Ok(config)
}

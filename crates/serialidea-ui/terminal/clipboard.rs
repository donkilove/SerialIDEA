use crate::Workbench;
use rune::{ClipboardOffer, PointerPress, PopupItem, PopupMenu, Tx};
use serialidea_core::{codec::Rows, highlight::format_bytes_text, rx_stream::TextEncoding};

pub(super) fn copy_text(tx: &mut Tx, text: String, frames: usize) {
    tx.copy_then(text, move |s: &mut Workbench, result, _| {
        s.model.note = if result.is_ok() {
            format!("已复制 {frames} 帧")
        } else {
            "写入剪贴板失败，请重试".into()
        };
    });
}

fn copy_bytes(tx: &mut Tx, rows: &Rows, kind: &str) {
    let size = rows.iter().map(|p| p.bytes.len()).sum();
    let mut bytes = Vec::with_capacity(size);
    for p in rows {
        bytes.extend_from_slice(&p.bytes);
    }
    // The original stream has no separators between frames. Plain-text
    // clipboard consumers also need a lossless representation, including NUL.
    match kind {
        "copy-raw" => copy_raw(tx, bytes),
        "copy-ascii" => copy_text(tx, bytes.escape_ascii().to_string(), rows.len()),
        _ => copy_text(
            tx,
            format_bytes_text(&bytes, 'H', TextEncoding::Utf8),
            rows.len(),
        ),
    }
}

pub(super) fn copy_raw(tx: &mut Tx, bytes: Vec<u8>) {
    let size = bytes.len();
    let text = format_bytes_text(&bytes, 'H', TextEncoding::Utf8);
    let offer = ClipboardOffer::new()
        .mime("application/octet-stream", bytes)
        .text(text);
    tx.copy_formats_then(offer, move |s: &mut Workbench, result, _| {
        s.model.note = if result.is_ok() {
            format!("已复制 {size} 个原始字节，文本粘贴为 HEX")
        } else {
            "写入二进制剪贴板失败，请选择复制 HEX".into()
        };
    });
}

pub(super) fn context(s: &mut Workbench, id: u64, pos: PointerPress, tx: &mut Tx) {
    let t = s.model.tab_mut();
    if t.index_of(id).is_none() {
        return;
    }
    if !t.selection().is_some_and(|range| range.contains(id)) {
        t.select(id);
    }
    // Capture only the selected Arcs. A live ring can turn over while the
    // native menu is open. Copy the exact selection the user right-clicked.
    let rows = t.selected_rows();
    // The displayed stream text can depend on bytes outside this selection,
    // and its decoder cache can expire before the menu resolves.
    let decoded = t.raw.as_ref().map(|_| t.format_rows(&rows));
    let tab_id = t.id.clone();
    let epoch = t.epoch;
    let mark = if t.interaction.bookmarks.contains(&id) {
        "移除书签"
    } else {
        "添加书签"
    };
    let menu = PopupMenu::new()
        .item(PopupItem::new(
            "copy-selection",
            format!("复制选中日志（{} 帧）", rows.len()),
        ))
        .item(PopupItem::new("copy-hex", "复制 HEX"))
        .item(PopupItem::new(
            "copy-ascii",
            "复制 ASCII（转义控制和非 ASCII 字节）",
        ))
        .item(PopupItem::new("copy-raw", "复制原始字节（文本为 HEX）"))
        .separator()
        .item(PopupItem::new("bookmark", format!("{mark}  #{id}")))
        .item(PopupItem::new("expand", format!("展开整帧  #{id}")))
        .item(PopupItem::new("inspect", "在检查器中查看"));
    tx.popup_menu(menu, pos, move |s: &mut Workbench, picked, tx| {
        let t = s.model.tab_mut();
        if t.id != tab_id || t.epoch != epoch {
            return;
        }
        match picked {
            Some("copy-selection") => copy_text(
                tx,
                decoded.unwrap_or_else(|| t.format_rows(&rows)),
                rows.len(),
            ),
            Some(kind @ ("copy-hex" | "copy-ascii" | "copy-raw")) => copy_bytes(tx, &rows, kind),
            None => {}
            _ if t.index_of(id).is_none() => s.model.note = "该帧已不在当前视图中".into(),
            Some("bookmark") => t.toggle_bookmark(id),
            Some("expand") => super::interaction::expand(t, id, tx),
            Some("inspect") => {
                t.select(id);
                s.model.layout.right_panel = Some("inspector".into());
            }
            _ => {}
        }
    });
}

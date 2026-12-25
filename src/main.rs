mod data;
mod link;
mod settings;

use gpui::{prelude::*, *};
use gpui_component::input::InputEvent as EditorEvent;
use gpui_component::{
    button::*,
    input::{Input, InputState},
    *,
};
use std::time::Duration;

const BG: u32 = 0xff101317;
const PANEL: u32 = 0xff171a1f;
const SURFACE: u32 = 0xff1e2229;
const LINE: u32 = 0xff292e36;
const TEXT: u32 = 0xffe3e7ec;
const MUTED: u32 = 0xff929aa6;
const GREEN: u32 = 0xff66d9a5;
const BLUE: u32 = 0xff76b7ff;
const AMBER: u32 = 0xffffc46b;

fn color(c: u32) -> gpui::Hsla {
    // Palette constants use 0xAARRGGBB; GPUI's rgba() expects 0xRRGGBBAA.
    // rgb() reads the lower 24 bits and makes the color fully opaque.
    gpui::Hsla::from(gpui::rgb(c))
}
fn line_value(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "ON",
        Some(false) => "OFF",
        None => "—",
    }
}
fn fmt_bytes(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2} MB", n as f64 / 1_000_000.0)
    } else if n >= 1000 {
        format!("{:.1} KB", n as f64 / 1000.0)
    } else {
        format!("{n} B")
    }
}

struct AppState {
    ports: Vec<String>,
    selected: String,
    baud: String,
    bits: String,
    stop: String,
    parity: char,
    flow: char,
    send_mode: char,
    checksum: char,
    dtr: bool,
    rts: bool,
    lines: link::LineStates,
    link: Option<link::Link>,
    connected: bool,
    opening: bool,
    log: data::Log,
    input: Entity<InputState>,
    baud_input: Entity<InputState>,
    view_mode: char,
    presets: Vec<String>,
    ending: usize,
    follow: bool,
    show_time: bool,
    auto_send: bool,
    interval_ms: u64,
    interval_input: Entity<InputState>,
    last_auto_send: std::time::Instant,
    file_sending: bool,
    file_progress: Option<(u64, u64)>,
    capture_active: bool,
    error: Option<String>,
    opened_at: Option<std::time::Instant>,
    byte_time: std::time::Instant,
    rx_rate: u64,
    tx_rate: u64,
    last_rx: u64,
    last_tx: u64,
    scroll: UniformListScrollHandle,
    input_subscription: Option<Subscription>,
    last_enter: Option<std::time::Instant>,
}

impl AppState {
    fn persist_settings(&mut self, cx: &App) {
        let settings = settings::Settings {
            port: self.selected.clone(),
            baud: self.baud_input.read(cx).value().to_string(),
            bits: self.bits.clone(),
            stop: self.stop.clone(),
            parity: self.parity,
            flow: self.flow,
            send_mode: self.send_mode,
            checksum: self.checksum,
            view_mode: self.view_mode,
            presets: self.presets.clone(),
            ending: self.ending,
            follow: self.follow,
            show_time: self.show_time,
            interval_ms: self.interval_ms,
        };
        if let Err(error) = settings.save() {
            self.error = Some(format!("保存设置失败：{error}"));
        }
    }

    fn refresh_ports(&mut self, mut new: Vec<String>, cx: &mut Context<Self>) {
        new.push("模拟回环".into());
        if self.link.is_some() || self.ports == new {
            return;
        }
        if !new.contains(&self.selected) {
            self.selected = "模拟回环".into();
        }
        self.ports = new;
        cx.notify();
    }

    fn clear(&mut self) {
        self.log = data::Log::default();
        self.last_rx = 0;
        self.last_tx = 0;
        self.rx_rate = 0;
        self.tx_rate = 0;
        self.byte_time = std::time::Instant::now();
    }

    fn follow_latest(&self) {
        if self.follow && self.log.frozen.is_none() && !self.log.rows.is_empty() {
            self.scroll
                .scroll_to_item(self.log.rows.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.connected || self.opening {
            self.link = None;
            self.connected = false;
            self.opening = false;
            self.auto_send = false;
            self.file_sending = false;
            self.file_progress = None;
            self.capture_active = false;
            self.opened_at = None;
            self.error = None;
            cx.notify();
            return;
        }
        let baud_text = self.baud_input.read(cx).value().to_string();
        let baud = match baud_text.parse::<u32>() {
            Ok(v) if v > 0 => v,
            _ => {
                self.error = Some("波特率需为正整数".into());
                cx.notify();
                return;
            }
        };
        let bits = match self.bits.parse::<u8>() {
            Ok(v) if (5..=8).contains(&v) => v,
            _ => {
                self.error = Some("数据位需为 5–8".into());
                cx.notify();
                return;
            }
        };
        let stop = match self.stop.parse::<u8>() {
            Ok(v) if v == 1 || v == 2 => v,
            _ => {
                self.error = Some("停止位需为 1 或 2".into());
                cx.notify();
                return;
            }
        };
        self.link = Some(link::open(link::Config {
            port: if self.selected == "模拟回环" {
                None
            } else {
                Some(self.selected.clone())
            },
            baud,
            bits,
            stop,
            parity: self.parity,
            flow: self.flow,
        }));
        self.dtr = false;
        self.rts = false;
        self.lines = link::LineStates::default();
        self.baud = baud.to_string();
        self.opening = true;
        self.error = None;
        self.persist_settings(cx);
        cx.notify();
    }

    fn set_line(&mut self, dtr: bool, enabled: bool, cx: &mut Context<Self>) {
        let Some(link) = self.link.as_ref().filter(|_| self.connected) else {
            return;
        };
        let result = if dtr {
            link.set_dtr(enabled)
        } else {
            link.set_rts(enabled)
        };
        if let Err(error) = result {
            self.error = Some(error);
        } else if dtr {
            self.dtr = enabled;
        } else {
            self.rts = enabled;
        }
        cx.notify();
    }

    fn choose_file(&mut self, cx: &mut Context<Self>) {
        if !self.connected || self.file_sending {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要发送的文件".into()),
        });
        let app = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = dialog.await;
            let _ = app.update(cx, |this, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        if let Some(link) = this.link.as_ref().filter(|_| this.connected) {
                            match link.send_file(path) {
                                Ok(()) => {
                                    this.file_sending = true;
                                    this.auto_send = false;
                                    this.file_progress = Some((0, 0));
                                    this.error = None;
                                }
                                Err(error) => this.error = Some(error),
                            }
                        }
                    }
                    cx.notify();
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => {
                    this.error = Some(format!("打开文件选择器失败：{error}"));
                    cx.notify();
                }
                Err(error) => {
                    this.error = Some(format!("文件选择器已关闭：{error}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choose_capture_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connected || self.capture_active {
            return;
        }
        let now = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let suggested_name = format!("comtester-rx-{now}.bin");
        let directory = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let dialog = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        let app = cx.entity();
        cx.spawn_in(window, async move |_, cx| match dialog.await {
            Ok(Ok(Some(path))) => {
                let _ = app.update(cx, |this, cx| {
                    if let Some(link) = this.link.as_ref().filter(|_| this.connected) {
                        if let Err(error) = link.start_capture(path) {
                            this.error = Some(error);
                        } else {
                            this.error = None;
                        }
                    }
                    cx.notify();
                });
            }
            Ok(Ok(None)) => {}
            Ok(Err(error)) => {
                let _ = app.update(cx, |this, cx| {
                    this.error = Some(format!("打开保存对话框失败：{error}"));
                    cx.notify();
                });
            }
            Err(error) => {
                let _ = app.update(cx, |this, cx| {
                    this.error = Some(format!("保存对话框已关闭：{error}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn stop_capture(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.link.as_ref() {
            if let Err(error) = link.stop_capture() {
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    fn load_text_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要载入的文本文件".into()),
        });
        let input = self.input.clone();
        let app = cx.entity();
        cx.spawn_in(window, async move |_, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => std::fs::read_to_string(path)
                        .map(Some)
                        .map_err(|error| format!("无法载入UTF-8文本文件：{error}")),
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(format!("打开文件选择器失败：{error}")),
                Err(error) => Err(format!("文件选择器已关闭：{error}")),
            };
            match result {
                Ok(Some(contents)) => {
                    let _ = input.update_in(cx, |input, window, cx| {
                        input.set_value(contents, window, cx);
                    });
                }
                Ok(None) => {}
                Err(error) => {
                    let _ = app.update(cx, |this, cx| {
                        this.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn cancel_file(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.link.as_ref() {
            link.cancel_file();
        }
        cx.notify();
    }

    fn save_preset(&mut self, slot: usize, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().to_string();
        if value.is_empty() {
            self.error = Some("发送内容为空，无法保存预设".into());
        } else {
            if self.presets.len() <= slot {
                self.presets.resize(slot + 1, String::new());
            }
            self.presets[slot] = value;
            self.persist_settings(cx);
            self.error = None;
        }
        cx.notify();
    }

    fn load_preset(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self
            .presets
            .get(slot)
            .filter(|value| !value.is_empty())
            .cloned()
        else {
            self.error = Some("该预设槽位为空".into());
            cx.notify();
            return;
        };
        self.input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
        });
        self.error = None;
        cx.notify();
    }

    fn save_log(&mut self, cx: &mut Context<Self>) {
        let contents = self
            .log
            .snapshot(self.view_mode, self.show_time)
            .into_bytes();
        let now = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let suggested_name = format!("comtester-log-{now}.txt");
        let directory = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let dialog = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn(async move |app, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(path))) => std::fs::write(path, contents)
                    .map_err(|error| format!("保存终端记录失败：{error}")),
                Ok(Ok(None)) => Ok(()),
                Ok(Err(error)) => Err(format!("打开保存对话框失败：{error}")),
                Err(error) => Err(format!("保存对话框已关闭：{error}")),
            };
            if let Err(error) = result {
                let _ = app.update(cx, |this, cx| {
                    this.error = Some(error);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn save_received(&mut self, raw: bool, cx: &mut Context<Self>) {
        let (contents, extension) = if raw {
            (self.log.received_bytes(), "bin")
        } else {
            (
                self.log
                    .received_snapshot(self.view_mode, self.show_time)
                    .into_bytes(),
                "txt",
            )
        };
        let now = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let suggested_name = format!("comtester-rx-{now}.{extension}");
        let directory = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let dialog = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn(async move |app, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(path))) => std::fs::write(path, contents)
                    .map_err(|error| format!("保存接收数据失败：{error}")),
                Ok(Ok(None)) => Ok(()),
                Ok(Err(error)) => Err(format!("打开保存对话框失败：{error}")),
                Err(error) => Err(format!("保存对话框已关闭：{error}")),
            };
            if let Err(error) = result {
                let _ = app.update(cx, |this, cx| {
                    this.error = Some(error);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn toggle_auto_send(&mut self, cx: &mut Context<Self>) {
        if self.auto_send {
            self.auto_send = false;
        } else if self.file_sending {
            self.error = Some("文件发送进行中，请等待完成或先停止文件发送".into());
        } else if self.connected {
            let interval_text = self.interval_input.read(cx).value().to_string();
            let Some(interval_ms) = settings::parse_interval(&interval_text) else {
                self.error = Some("间隔需为 1–3600000 毫秒的正整数".into());
                cx.notify();
                return;
            };
            match data::encode(
                &self.input.read(cx).value().to_string(),
                self.send_mode,
                self.checksum,
                self.ending,
            ) {
                Ok(_) => {
                    self.interval_ms = interval_ms;
                    self.auto_send = true;
                    self.last_auto_send = std::time::Instant::now();
                    self.error = None;
                    self.persist_settings(cx);
                }
                Err(error) => self.error = Some(error),
            }
        } else {
            self.error = Some("请先连接串口或打开模拟回环".into());
        }
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.file_sending {
            self.error = Some("文件发送进行中，请等待完成或先停止文件发送".into());
            cx.notify();
            return;
        }
        let value = self.input.read(cx).value().to_string();
        let bytes = match data::encode(&value, self.send_mode, self.checksum, self.ending) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        let Some(link) = self.link.as_ref().filter(|_| self.connected) else {
            self.error = Some("请先连接串口或打开模拟回环".into());
            cx.notify();
            return;
        };
        self.error = link.send(bytes).err();
        cx.notify();
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.input_subscription.is_none() {
            let sub = cx.subscribe_in(
                &self.input,
                window,
                |this, _, event: &EditorEvent, _, cx| {
                    if matches!(event, EditorEvent::PressEnter { secondary: false }) {
                        let now = std::time::Instant::now();
                        let repeated = this
                            .last_enter
                            .map(|t| now.duration_since(t) < Duration::from_millis(350))
                            .unwrap_or(false);
                        this.last_enter = Some(now);
                        if !repeated {
                            this.send(cx);
                        }
                    }
                },
            );
            self.input_subscription = Some(sub);
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(BG))
            .text_color(color(TEXT))
            .font_family("Segoe UI")
            .child(self.titlebar())
            .child(self.workspace(window, cx))
            .child(self.footer())
    }
}

impl AppState {
    fn titlebar(&self) -> impl IntoElement {
        div()
            .h(px(46.))
            .w_full()
            .flex()
            .items_center()
            .px(px(18.))
            .gap(px(10.))
            .bg(color(PANEL))
            .border_b_1()
            .border_color(color(LINE))
            .child(
                div()
                    .text_color(color(GREEN))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(17.))
                    .child("◈"),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(14.))
                    .child("ComTester"),
            )
            .child(
                div()
                    .text_color(color(MUTED))
                    .text_size(px(11.))
                    .ml(px(2.))
                    .child("SERIAL WORKBENCH"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_color(color(MUTED))
                    .text_size(px(11.))
                    .child("GPUI  ·  0.1.0"),
            )
    }

    fn workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .min_h(px(0.))
            .child(self.sidebar(cx))
            .child(self.terminal(window, cx))
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.clone();
        let is_serial = self.selected != "模拟回环";
        let connected = self.connected;
        let opening = self.opening;
        let border = |label: &'static str| {
            div()
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(MUTED))
                .mt(px(15.))
                .mb(px(8.))
                .child(label)
        };
        div()
            .w(px(258.))
            .flex()
            .flex_col()
            .px(px(17.))
            .py(px(12.))
            .bg(color(PANEL))
            .border_r_1()
            .border_color(color(LINE))
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("连接设置"),
                    )
                    .child(
                        div()
                            .text_color(color(GREEN))
                            .text_size(px(10.))
                            .child(if connected {
                                "● 参数已锁定"
                            } else if opening {
                                "连接中"
                            } else {
                                "可配置"
                            }),
                    ),
            )
            .child(border("设备"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .id("ports")
                    .max_h(px(150.))
                    .overflow_y_scroll()
                    .children(self.ports.iter().cloned().map(|p| {
                        let active = p == selected;
                        let for_click = p.clone();
                        div()
                            .id(SharedString::from(format!("port-{p}")))
                            .h(px(30.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(color(if active { SURFACE } else { PANEL }))
                            .border_1()
                            .border_color(color(if active { GREEN } else { PANEL }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if this.link.is_some() {
                                        return;
                                    }
                                    this.selected = for_click.clone();
                                    this.error = None;
                                    this.persist_settings(cx);
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(color(if p == "模拟回环" {
                                        AMBER
                                    } else if active {
                                        GREEN
                                    } else {
                                        MUTED
                                    }))
                                    .child(if p == "模拟回环" { "⟳" } else { "◉" }),
                            )
                            .child(div().text_size(px(12.)).child(p))
                            .child(if active {
                                div()
                                    .ml_auto()
                                    .text_size(px(9.))
                                    .text_color(color(GREEN))
                                    .child("SELECTED")
                            } else {
                                div().ml_auto()
                            })
                    })),
            )
            .child(border("通信参数"))
            .child(self.field_label("BAUD RATE"))
            .child(self.text_field())
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(10.))
                    .child(div().flex_1().child(self.field_label("DATA BITS")).child(
                        self.small_choice(
                            self.bits.clone(),
                            &[("5", "5"), ("6", "6"), ("7", "7"), ("8", "8")],
                            0,
                            cx,
                        ),
                    ))
                    .child(div().flex_1().child(self.field_label("STOP BITS")).child(
                        self.small_choice(self.stop.clone(), &[("1", "1"), ("2", "2")], 1, cx),
                    )),
            )
            .child(div().mt(px(10.)).child(self.field_label("PARITY")))
            .child(div().mt(px(5.)).child(self.small_choice(
                match self.parity {
                    'N' => "None".into(),
                    'O' => "Odd".into(),
                    _ => "Even".into(),
                },
                &[("None", "N"), ("Odd", "O"), ("Even", "E")],
                2,
                cx,
            )))
            .child(div().mt(px(10.)).child(self.field_label("FLOW CONTROL")))
            .child(div().mt(px(5.)).child(self.small_choice(
                match self.flow {
                    'N' => "None".into(),
                    'H' => "RTS/CTS".into(),
                    _ => "XON/XOFF".into(),
                },
                &[("None", "N"), ("RTS/CTS", "H"), ("XON/XOFF", "S")],
                3,
                cx,
            )))
            .child(div().mt(px(10.)).child(self.field_label("MODEM LINES")))
            .child(
                div().flex().gap(px(6.)).children(
                    [("DTR", self.dtr), ("RTS", self.rts)]
                        .into_iter()
                        .map(|(label, active)| {
                            let is_dtr = label == "DTR";
                            div()
                                .id(SharedString::from(format!("line-{label}")))
                                .flex_1()
                                .h(px(25.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(10.))
                                .text_color(color(if active { GREEN } else { MUTED }))
                                .bg(color(if active { SURFACE } else { PANEL }))
                                .border_1()
                                .border_color(color(if active { GREEN } else { LINE }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        let enabled = if is_dtr { !this.dtr } else { !this.rts };
                                        this.set_line(is_dtr, enabled, cx);
                                    }),
                                )
                                .child(if active {
                                    format!("{label} · ON")
                                } else {
                                    format!("{label} · OFF")
                                })
                        }),
                ),
            )
            .child(
                div()
                    .mt(px(7.))
                    .flex()
                    .justify_between()
                    .text_size(px(9.))
                    .text_color(color(MUTED))
                    .child(format!("CTS {}", line_value(self.lines.cts)))
                    .child(format!("DSR {}", line_value(self.lines.dsr)))
                    .child(format!("RI {}", line_value(self.lines.ri)))
                    .child(format!("CD {}", line_value(self.lines.cd))),
            )
            .child(div().flex_1())
            .child(if let Some(message) = self.error.as_ref() {
                div()
                    .mb(px(8.))
                    .px(px(9.))
                    .py(px(7.))
                    .rounded(px(5.))
                    .bg(color(0xff332520))
                    .text_color(color(AMBER))
                    .text_size(px(10.))
                    .child(message.clone())
            } else {
                div()
            })
            .child(
                Button::new("connect")
                    .w_full()
                    .h(px(34.))
                    .primary()
                    .label(if connected {
                        "断开连接"
                    } else if opening {
                        "取消连接"
                    } else if is_serial {
                        "连接串口"
                    } else {
                        "启动模拟回环"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(9.))
                    .text_color(color(MUTED))
                    .child("HEX 输入 · CRLF / LF / CR 发送"),
            )
    }

    fn field_label(&self, label: &'static str) -> impl IntoElement {
        div()
            .text_size(px(9.))
            .font_weight(FontWeight::BOLD)
            .text_color(color(MUTED))
            .mb(px(5.))
            .child(label)
    }
    fn text_field(&self) -> impl IntoElement {
        div()
            .h(px(30.))
            .px(px(9.))
            .flex()
            .items_center()
            .bg(color(SURFACE))
            .rounded(px(5.))
            .border_1()
            .border_color(color(LINE))
            .child(
                Input::new(&self.baud_input)
                    .appearance(false)
                    .small()
                    .w_full(),
            )
    }
    fn small_choice(
        &self,
        _current: String,
        choices: &[(&'static str, &'static str)],
        kind: u8,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bits = self.bits.clone();
        let stop = self.stop.clone();
        let parity = self.parity;
        let flow = self.flow;
        div()
            .h(px(29.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(2.))
            .bg(color(SURFACE))
            .rounded(px(5.))
            .border_1()
            .border_color(color(LINE))
            .children(choices.iter().map(move |(label, value)| {
                let value = *value;
                let active = match kind {
                    0 => bits == value,
                    1 => stop == value,
                    2 => match parity {
                        'N' => value == "N",
                        'O' => value == "O",
                        _ => value == "E",
                    },
                    _ => flow.to_string() == value,
                };
                let val = value.to_string();
                div()
                    .id(SharedString::from(format!("choice-{kind}-{value}")))
                    .flex_1()
                    .h(px(21.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(3.))
                    .cursor_pointer()
                    .text_size(px(10.))
                    .text_color(color(if active { TEXT } else { MUTED }))
                    .bg(color(if active { 0xff343a43 } else { SURFACE }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if this.link.is_some() {
                                return;
                            }
                            match kind {
                                0 => this.bits = val.clone(),
                                1 => this.stop = val.clone(),
                                2 => this.parity = val.chars().next().unwrap(),
                                _ => this.flow = val.chars().next().unwrap(),
                            };
                            this.persist_settings(cx);
                            cx.notify();
                        }),
                    )
                    .child(*label)
            }))
    }

    fn terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.log.visible().len();
        let view = cx.entity();
        let mode = self.view_mode;
        let follow = self.follow;
        let show_time = self.show_time;
        div()
            .flex_1()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .bg(color(BG))
            .child(
                div()
                    .h(px(38.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(18.))
                    .border_b_1()
                    .border_color(color(LINE))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(TEXT))
                            .child("▤  串口终端"),
                    )
                    .child(div().text_size(px(10.)).text_color(color(MUTED)).child(
                        if self.log.frozen.is_some() {
                            "已冻结 · 新数据仍在接收"
                        } else if self.connected {
                            "实时记录"
                        } else {
                            "未连接"
                        },
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(color(MUTED))
                            .child(format!("{count} 条记录")),
                    ),
            )
            .child(
                div()
                    .h(px(35.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .bg(color(PANEL))
                    .border_b_1()
                    .border_color(color(LINE))
                    .child(
                        div()
                            .mr(px(4.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("VIEW"),
                    )
                    .child(self.toggle("UTF-8", self.view_mode == 'T', true, cx))
                    .child(self.toggle("HEX", self.view_mode == 'H', false, cx))
                    .child(self.toggle("DEC", self.view_mode == 'D', false, cx))
                    .child(div().mx(px(7.)).w(px(1.)).h(px(15.)).bg(color(LINE)))
                    .child(self.toggle("时间戳", self.show_time, true, cx))
                    .child(self.toggle("自动滚动", follow, true, cx))
                    .child(self.toggle("冻结视图", self.log.frozen.is_some(), false, cx))
                    .child(div().flex_1())
                    .child(if self.log.expired > 0 || self.log.lost > 0 {
                        div()
                            .text_size(px(9.))
                            .text_color(color(AMBER))
                            .child(format!(
                                "丢弃 {} · 截断 {}",
                                fmt_bytes(self.log.lost),
                                self.log.expired
                            ))
                    } else {
                        div()
                    })
                    .child(div().mx(px(4.)).w(px(1.)).h(px(15.)).bg(color(LINE)))
                    .child(
                        div()
                            .id("capture-rx")
                            .px(px(7.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(10.))
                            .text_color(color(if self.capture_active { AMBER } else { MUTED }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    if this.capture_active {
                                        this.stop_capture(cx);
                                    } else {
                                        this.choose_capture_file(window, cx);
                                    }
                                }),
                            )
                            .child(if self.capture_active {
                                "停止记录"
                            } else {
                                "接收写入文件"
                            }),
                    )
                    .child(self.action("复制", cx, |this, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            this.log.snapshot(this.view_mode, this.show_time),
                        ));
                    }))
                    .child(self.action("保存记录", cx, |this, cx| {
                        this.save_log(cx);
                    }))
                    .child(self.action("保存文本", cx, |this, cx| {
                        this.save_received(false, cx);
                    }))
                    .child(self.action("保存原始", cx, |this, cx| {
                        this.save_received(true, cx);
                    }))
                    .child(self.action("清空", cx, |this, cx| {
                        this.clear();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("terminal-viewport")
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(14.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when(count == 0, |el| {
                        el.child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_3()
                                .text_color(color(MUTED))
                                .child(div().text_size(px(17.)).text_color(color(TEXT)).child(
                                    if self.log.frozen.is_some() {
                                        "显示已冻结"
                                    } else if self.connected {
                                        "等待数据"
                                    } else {
                                        "选择设备并连接"
                                    },
                                ))
                                .child(div().text_size(px(13.)).child(
                                    if self.log.frozen.is_some() {
                                        "点击冻结视图恢复实时记录"
                                    } else if self.selected == "模拟回环" {
                                        "回环连接后，在下方输入 Hello 并按 Enter，查看 TX 和 RX"
                                    } else {
                                        "未接设备时，可选择左侧的模拟回环"
                                    },
                                )),
                        )
                    })
                    .when(count > 0, |el| {
                        el.child(
                            uniform_list("terminal-log", count, move |range, _, app| {
                                let rows = view.read(app).log.visible();
                                range
                                    .filter_map(|i| rows.get(i))
                                    .map(|packet| {
                                        let body = packet.text(mode);
                                        div()
                                            .font_family("Consolas")
                                            .h(px(27.))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .whitespace_nowrap()
                                            .when(show_time, |el| {
                                                el.child(
                                                    div()
                                                        .w(px(101.))
                                                        .flex_shrink_0()
                                                        .text_size(px(13.))
                                                        .text_color(color(MUTED))
                                                        .child(packet.time.clone()),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .w(px(25.))
                                                    .flex_shrink_0()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(color(if packet.tx {
                                                        AMBER
                                                    } else {
                                                        BLUE
                                                    }))
                                                    .child(packet.direction()),
                                            )
                                            .child(
                                                div()
                                                    .min_w(px(0.))
                                                    .text_size(px(15.))
                                                    .truncate()
                                                    .text_color(color(if packet.tx {
                                                        0xffd9bd91
                                                    } else {
                                                        TEXT
                                                    }))
                                                    .child(body),
                                            )
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .size_full()
                            .track_scroll(self.scroll.clone()),
                        )
                    }),
            )
            .child(self.composer(window, cx))
    }

    fn toggle(
        &self,
        label: &'static str,
        active: bool,
        is_green: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("toggle-{label}")))
            .px(px(7.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .text_size(px(10.))
            .text_color(color(if active {
                if is_green { GREEN } else { TEXT }
            } else {
                MUTED
            }))
            .bg(color(if active { SURFACE } else { PANEL }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    match label {
                        "UTF-8" => this.view_mode = 'T',
                        "HEX" => this.view_mode = 'H',
                        "DEC" => this.view_mode = 'D',
                        "时间戳" => this.show_time = !this.show_time,
                        "自动滚动" => this.follow = !this.follow,
                        "冻结视图" => {
                            if this.log.frozen.is_some() {
                                this.log.frozen = None
                            } else {
                                this.log.frozen = Some(this.log.rows.clone())
                            }
                        }
                        _ => {}
                    }
                    if matches!(label, "UTF-8" | "HEX" | "DEC" | "时间戳" | "自动滚动") {
                        this.persist_settings(cx);
                    }
                    this.follow_latest();
                    cx.notify();
                }),
            )
            .child(label)
    }
    fn action(
        &self,
        label: &'static str,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("action-{label}")))
            .px(px(7.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .text_size(px(10.))
            .text_color(color(MUTED))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| act(this, cx)),
            )
            .child(label)
    }

    fn composer(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let endings = ["无", "CRLF", "LF", "CR"];
        div()
            .px(px(14.))
            .pt(px(11.))
            .pb(px(10.))
            .bg(color(PANEL))
            .border_t_1()
            .border_color(color(LINE))
            .child(
                div()
                    .mb(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .mr(px(4.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("SEND"),
                    )
                    .children([("文本", 'T'), ("HEX", 'H'), ("DEC", 'D')].into_iter().map(
                        |(label, mode)| {
                            let active = self.send_mode == mode;
                            div()
                                .id(SharedString::from(format!("send-mode-{mode}")))
                                .px(px(7.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(10.))
                                .text_color(color(if active { TEXT } else { MUTED }))
                                .bg(color(if active { SURFACE } else { PANEL }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.send_mode = mode;
                                        this.ending = if mode == 'T' { 1 } else { 0 };
                                        this.error = None;
                                        this.persist_settings(cx);
                                        cx.notify();
                                    }),
                                )
                                .child(label)
                        },
                    ))
                    .children((0..8).map(|slot| {
                        let saved = self
                            .presets
                            .get(slot)
                            .is_some_and(|preset| !preset.is_empty());
                        div()
                            .id(SharedString::from(format!("preset-{slot}")))
                            .px(px(5.))
                            .py(px(3.))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .text_size(px(9.))
                            .text_color(color(if saved { GREEN } else { MUTED }))
                            .bg(color(if saved { SURFACE } else { PANEL }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.load_preset(slot, window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _, _, cx| {
                                    this.save_preset(slot, cx);
                                }),
                            )
                            .child(format!("{}{}", slot + 1, if saved { "*" } else { "" }))
                    }))
                    .child(div().mx(px(3.)).w(px(1.)).h(px(14.)).bg(color(LINE)))
                    .child(
                        div()
                            .text_size(px(9.))
                            .text_color(color(MUTED))
                            .child("槽位：左键载入 · 右键保存"),
                    )
                    .child(
                        div()
                            .id("load-text-file")
                            .px(px(7.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(10.))
                            .text_color(color(MUTED))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.load_text_file(window, cx);
                                }),
                            )
                            .child("载入文本"),
                    )
                    .child(self.action(
                        if self.file_sending {
                            "停止文件"
                        } else {
                            "发送文件"
                        },
                        cx,
                        |this, cx| {
                            if this.file_sending {
                                this.cancel_file(cx);
                            } else {
                                this.choose_file(cx);
                            }
                        },
                    ))
                    .child(div().flex_1())
                    .child(
                        Button::new("send")
                            .small()
                            .primary()
                            .label("发送  ↵")
                            .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                    ),
            )
            .child(
                div()
                    .mt(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .mr(px(2.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("结束符"),
                    )
                    .children(endings.iter().enumerate().map(|(i, label)| {
                        let active = i == self.ending;
                        div()
                            .id(SharedString::from(format!("ending-{i}")))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .text_size(px(9.))
                            .text_color(color(if active { TEXT } else { MUTED }))
                            .bg(color(if active { SURFACE } else { PANEL }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.ending = i;
                                    this.persist_settings(cx);
                                    cx.notify();
                                }),
                            )
                            .child(*label)
                    }))
                    .child(div().mx(px(3.)).w(px(1.)).h(px(14.)).bg(color(LINE)))
                    .child(
                        div()
                            .mr(px(2.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("定时"),
                    )
                    .children([100, 500, 1000].into_iter().map(|interval| {
                        let active = self.interval_ms == interval;
                        div()
                            .id(SharedString::from(format!("interval-{interval}")))
                            .px(px(5.))
                            .py(px(3.))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .text_size(px(9.))
                            .text_color(color(if active { BLUE } else { MUTED }))
                            .bg(color(if active { SURFACE } else { PANEL }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.interval_ms = interval;
                                    this.last_auto_send = std::time::Instant::now();
                                    this.interval_input.update(cx, |input, cx| {
                                        input.set_value(interval.to_string(), window, cx);
                                    });
                                    this.persist_settings(cx);
                                    cx.notify();
                                }),
                            )
                            .child(format!("{interval}ms"))
                    }))
                    .child(
                        div()
                            .w(px(58.))
                            .h(px(24.))
                            .px(px(5.))
                            .flex()
                            .items_center()
                            .bg(color(SURFACE))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(color(LINE))
                            .child(
                                Input::new(&self.interval_input)
                                    .appearance(false)
                                    .small()
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("auto-send")
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .text_size(px(9.))
                            .text_color(color(if self.auto_send { GREEN } else { MUTED }))
                            .bg(color(if self.auto_send { SURFACE } else { PANEL }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.toggle_auto_send(cx)),
                            )
                            .child(if self.auto_send {
                                "停止定时"
                            } else {
                                "定时发送"
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(9.))
                            .text_color(color(MUTED))
                            .child("周期 1–3600000 ms"),
                    ),
            )
            .child(
                div()
                    .mt(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .mr(px(4.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child("校验"),
                    )
                    .children(
                        [
                            ("无", 'N'),
                            ("XOR-8", 'X'),
                            ("SUM-8", 'S'),
                            ("CRC-16/MODBUS", 'C'),
                        ]
                        .into_iter()
                        .map(|(label, checksum)| {
                            let active = self.checksum == checksum;
                            div()
                                .id(SharedString::from(format!("checksum-{checksum}")))
                                .px(px(6.))
                                .py(px(3.))
                                .rounded(px(3.))
                                .cursor_pointer()
                                .text_size(px(9.))
                                .text_color(color(if active { GREEN } else { MUTED }))
                                .bg(color(if active { SURFACE } else { PANEL }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.checksum = checksum;
                                        this.persist_settings(cx);
                                        cx.notify();
                                    }),
                                )
                                .child(label)
                        }),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(9.))
                            .text_color(color(MUTED))
                            .child("附加于负载后、行结束符前 · CRC 低字节在前"),
                    ),
            )
            .child(if let Some((sent, total)) = self.file_progress {
                div()
                    .mt(px(6.))
                    .text_size(px(9.))
                    .text_color(color(BLUE))
                    .child(if total == 0 {
                        "正在发送空文件".into()
                    } else {
                        format!("文件发送 {sent} / {total} 字节")
                    })
            } else {
                div()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .flex_1()
                            .h(px(35.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .bg(color(SURFACE))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(color(LINE))
                            .child(Input::new(&self.input).appearance(false).small().w_full()),
                    )
                    .child(
                        div()
                            .w(px(67.))
                            .text_size(px(9.))
                            .text_color(color(MUTED))
                            .child("Enter 发送"),
                    ),
            )
    }

    fn footer(&self) -> impl IntoElement {
        let status = if self.connected {
            "已连接"
        } else if self.opening {
            "连接中"
        } else {
            "未连接"
        };
        div()
            .h(px(28.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(7.))
            .bg(color(PANEL))
            .border_t_1()
            .border_color(color(LINE))
            .child(
                div()
                    .text_size(px(9.))
                    .text_color(color(if self.connected {
                        GREEN
                    } else if self.opening {
                        AMBER
                    } else {
                        MUTED
                    }))
                    .child(if self.connected {
                        "●"
                    } else if self.opening {
                        "◌"
                    } else {
                        "○"
                    }),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(color(if self.connected { TEXT } else { MUTED }))
                    .child(status),
            )
            .child(div().w(px(1.)).h(px(12.)).mx(px(3.)).bg(color(LINE)))
            .child(
                div()
                    .text_size(px(9.))
                    .text_color(color(MUTED))
                    .child(if self.connected {
                        format!(
                            "{} · {} · {}{}{}{}",
                            self.selected,
                            self.baud,
                            self.bits,
                            match self.parity {
                                'N' => "N",
                                'O' => "O",
                                _ => "E",
                            },
                            self.stop,
                            match self.flow {
                                'N' => " · 无流控",
                                'H' => " · RTS/CTS",
                                _ => " · XON/XOFF",
                            }
                        )
                    } else {
                        "选择串口或模拟回环".into()
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .mr(px(10.))
                    .text_size(px(9.))
                    .text_color(color(BLUE))
                    .child(format!("↓ RX {}", fmt_bytes(self.log.rx))),
            )
            .child(
                div()
                    .mr(px(10.))
                    .text_size(px(9.))
                    .text_color(color(AMBER))
                    .child(format!("↑ TX {}", fmt_bytes(self.log.tx))),
            )
            .child(
                div()
                    .text_size(px(9.))
                    .text_color(color(MUTED))
                    .child(format!("{} 丢弃", fmt_bytes(self.log.lost))),
            )
    }
}

fn main() {
    Application::new().run(|cx| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let mut ports = link::ports();
        ports.push("模拟回环".into());
        let prefs = settings::Settings::load();
        let selected = if ports.contains(&prefs.port) {
            prefs.port.clone()
        } else {
            "模拟回环".into()
        };
        let bounds = Bounds::centered(None, size(px(1120.), px(730.)), cx);
        cx.spawn(async move |cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("ComTester".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx).placeholder("输入文本、HEX或十进制字节")
                    });
                    let baud_input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("波特率")
                            .default_value(prefs.baud.clone())
                    });
                    let interval_input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("毫秒")
                            .default_value(prefs.interval_ms.to_string())
                    });
                    let app = cx.new(|_| AppState {
                        ports,
                        selected,
                        baud: prefs.baud.clone(),
                        bits: prefs.bits.clone(),
                        stop: prefs.stop.clone(),
                        parity: prefs.parity,
                        flow: prefs.flow,
                        send_mode: prefs.send_mode,
                        checksum: prefs.checksum,
                        dtr: false,
                        rts: false,
                        lines: link::LineStates::default(),
                        link: None,
                        connected: false,
                        opening: false,
                        log: data::Log::default(),
                        input,
                        baud_input,
                        view_mode: prefs.view_mode,
                        presets: prefs.presets.clone(),
                        ending: prefs.ending,
                        follow: prefs.follow,
                        show_time: prefs.show_time,
                        auto_send: false,
                        interval_ms: prefs.interval_ms,
                        interval_input,
                        last_auto_send: std::time::Instant::now(),
                        file_sending: false,
                        file_progress: None,
                        capture_active: false,
                        error: None,
                        opened_at: None,
                        byte_time: std::time::Instant::now(),
                        rx_rate: 0,
                        tx_rate: 0,
                        last_rx: 0,
                        last_tx: 0,
                        scroll: UniformListScrollHandle::new(),
                        input_subscription: None,
                        last_enter: None,
                    });
                    let event_app = app.downgrade();
                    window
                        .spawn(cx, async move |cx| {
                            loop {
                                Timer::after(Duration::from_millis(30)).await;
                                let mut should_notify = false;
                                if event_app
                                    .update(cx, |this, cx| {
                                        for _ in 0..256 {
                                            let Some(link) = this.link.as_ref() else {
                                                break;
                                            };
                                            match link.events.try_recv() {
                                                Ok(link::Event::Opened) => {
                                                    this.clear();
                                                    this.connected = true;
                                                    this.opening = false;
                                                    this.opened_at =
                                                        Some(std::time::Instant::now());
                                                    this.error = None;
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::Data(tx, time, bytes)) => {
                                                    this.log.push(
                                                        time.format("%H:%M:%S%.3f").to_string(),
                                                        tx,
                                                        bytes,
                                                    );
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::Lost(n)) => {
                                                    this.log.lost += n as u64;
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::Lines(lines)) => {
                                                    this.lines = lines;
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::FileProgress { sent, total }) => {
                                                    this.file_progress = Some((sent, total));
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::FileFinished {
                                                    cancelled,
                                                    error,
                                                }) => {
                                                    this.file_sending = false;
                                                    this.file_progress = None;
                                                    if cancelled {
                                                        this.error = Some("文件发送已停止".into());
                                                    } else if let Some(error) = error {
                                                        this.error = Some(error);
                                                    }
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::CaptureState { active, error }) => {
                                                    this.capture_active = active;
                                                    if let Some(error) = error {
                                                        this.error = Some(error);
                                                    }
                                                    should_notify = true;
                                                }
                                                Ok(link::Event::Error(e)) => {
                                                    this.link = None;
                                                    this.connected = false;
                                                    this.opening = false;
                                                    this.auto_send = false;
                                                    this.file_sending = false;
                                                    this.file_progress = None;
                                                    this.capture_active = false;
                                                    this.opened_at = None;
                                                    this.error = Some(e);
                                                    should_notify = true;
                                                    break;
                                                }
                                                Err(_) => break,
                                            }
                                        }
                                        if should_notify {
                                            this.follow_latest();
                                        }
                                        if this.connected
                                            && this.byte_time.elapsed() >= Duration::from_secs(1)
                                        {
                                            should_notify = true;
                                            let elapsed =
                                                this.byte_time.elapsed().as_secs_f64().max(0.001);
                                            this.rx_rate = ((this.log.rx - this.last_rx) as f64
                                                / elapsed)
                                                as u64;
                                            this.tx_rate = ((this.log.tx - this.last_tx) as f64
                                                / elapsed)
                                                as u64;
                                            this.last_rx = this.log.rx;
                                            this.last_tx = this.log.tx;
                                            this.byte_time = std::time::Instant::now();
                                        }
                                        let send_due = this.auto_send
                                            && this.connected
                                            && this.last_auto_send.elapsed()
                                                >= Duration::from_millis(this.interval_ms);
                                        if send_due {
                                            this.last_auto_send = std::time::Instant::now();
                                            this.send(cx);
                                            if this.error.is_some() {
                                                this.auto_send = false;
                                            }
                                            should_notify = true;
                                        }
                                        if should_notify {
                                            cx.notify();
                                        }
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        })
                        .detach();
                    let port_app = app.downgrade();
                    window
                        .spawn(cx, async move |cx| {
                            loop {
                                Timer::after(Duration::from_secs(2)).await;
                                let ports = cx
                                    .background_executor()
                                    .spawn(async { link::ports() })
                                    .await;
                                if port_app
                                    .update(cx, |this, cx| this.refresh_ports(ports, cx))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        })
                        .detach();
                    cx.new(|cx| Root::new(app, window, cx))
                },
            )?;
            Ok::<(), Box<dyn std::error::Error>>(())
        })
        .detach();
    });
}

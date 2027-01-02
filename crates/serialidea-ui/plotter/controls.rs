use super::{
    chart::{Chart, Palette, reading},
    state::{Panel, Trace, WINDOWS},
};
use crate::{
    Action, FileTask, Model, Workbench,
    components::{icons::*, *},
    theme::{ACCENT, BORDER, CODE, INPUT, SOFT, TEXT, c},
    workbench::shell::Popup,
};
use rune::{Align, El, FileDialogOptions, FileDialogResult, Icon, Side, Tx, el, row};
use serialidea_core::plotter::{MAX_CHANNEL_NAME_BYTES, MAX_PLOT_CHANNELS, PlotProtocol};

const PROTOCOLS: [(PlotProtocol, &str, &str); 3] = [
    (PlotProtocol::Auto, "auto", "自动识别"),
    (PlotProtocol::Text, "text", "文本"),
    (PlotProtocol::JustFloat, "justfloat", "JustFloat"),
];

pub(crate) fn protocol_menu(m: &Model) -> El {
    let current = m.tab().trace.protocol;
    let mut menu = popover("plot-protocol-menu", "波形协议")
        .anchored("protocol", Side::Top, Align::Start, 5.)
        .w(148.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("波形解析协议")))
        .child(hline());
    for (proto, key, name) in PROTOCOLS {
        let active = current == proto;
        let mut item = button(format!("protocol-{key}"), name, active)
            .w_full()
            .h(28.)
            .child(small(name, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            s.dispatch(Action::Protocol(proto));
            if s.model.tab().trace.protocol == proto {
                s.model.tab_mut().trace.reset_plot_view();
            }
            s.model.shell.popup = None;
        }));
    }
    menu
}

pub(crate) fn window_menu(m: &Model) -> El {
    let current = m.tab().trace.limit();
    let mut menu = popover("plot-window-menu", "采样点数")
        .anchored("plot-window", Side::Top, Align::Start, 5.)
        .w(126.)
        .modal(true, |s: &mut Workbench| s.model.shell.popup = None)
        .child(line().h(26.).px(8.).child(bold("采样点数")))
        .child(hline());
    for (idx, count) in WINDOWS.into_iter().enumerate() {
        let active = current == count;
        let text = format!("{count} 点");
        let mut item = button(format!("plot-window-{count}"), &text, active)
            .w_full()
            .h(28.)
            .child(small(&text, if active { TEXT } else { SOFT }))
            .child(spacer());
        if active {
            item = item.child(glyph(&CHECK, 14., ACCENT));
        }
        menu = menu.child(item.on_press(move |s: &mut Workbench| {
            s.model.tab_mut().trace.set_window(idx);
            s.model.shell.popup = None;
        }));
    }
    menu
}

fn control(p: Palette, key: impl Into<String>, name: &str, active: bool) -> El {
    button(key, name, active)
        .h(24.)
        .px(5.)
        .gap(4.)
        .fill(c(if active { p.active } else { p.surface }))
        .hover(c(p.hover))
        .press(c(p.active))
}

fn icon(p: Palette, key: &str, name: &str, glyph_id: &'static Icon, active: bool) -> El {
    control(p, key, name, active)
        .size(24., 24.)
        .px(0.)
        .help(name)
        .child(glyph(glyph_id, 15., if active { p.accent } else { p.soft }))
}

fn caption(p: Palette, key: &str, name: &str, active: bool) -> El {
    control(p, key, name, active).child(small(name, if active { p.accent } else { p.soft }))
}

fn export(p: Palette, png: bool, enabled: bool) -> El {
    let (key, name, help, ext) = if png {
        (
            "plot-png",
            "PNG",
            "保存当前波形画面，含量程、图例和测量",
            "png",
        )
    } else {
        (
            "plot-csv",
            "CSV",
            "保存实时或冻结的全部采样，含隐藏通道",
            "csv",
        )
    };
    let item = control(p, key, name, false)
        .px(3.)
        .w(32.)
        .help(help)
        .child(code(name, if enabled { p.soft } else { p.muted }));
    if !enabled {
        return item.inert();
    }
    item.on_press(move |s: &mut Workbench, tx: &mut Tx| {
        let t = s.model.tab();
        let (id, generation) = (t.id.clone(), t.generation);
        let device = (t.device_revision, t.reconnect_count);
        let mut options = FileDialogOptions::new();
        options.title = format!("导出波形 · {name}");
        options.file_name = Some(format!("wave.{ext}"));
        tx.save_file(
            options.filter(name, &[ext]),
            move |s: &mut Workbench, result: FileDialogResult, _: &mut Tx| match result {
                Ok(Some(path)) => {
                    if s.model
                        .tabs
                        .iter()
                        .any(|t| t.id == id && (t.device_revision, t.reconnect_count) != device)
                    {
                        s.model.note = "会话已改变，请重新选择导出文件".into();
                        return;
                    }
                    if png {
                        if let Some(tab) = s
                            .model
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.id == id && tab.generation == generation)
                        {
                            tab.trace.scope.light = s.model.shell.light;
                        }
                        s.dispatch(Action::PlotImage(id, generation, path));
                    } else {
                        s.dispatch(Action::File(FileTask::Csv, id, generation, path));
                    }
                }
                Ok(None) => {}
                Err(error) => s.model.note = format!("文件对话框错误 {error:?}"),
            },
        );
    })
}

pub(super) fn toolbar(
    t: &Trace,
    chart: &Chart,
    width: f32,
    window_open: bool,
    protocol_open: bool,
) -> El {
    let p = chart.colors;
    let compact = width < 530.;
    let frozen = t.frozen.is_some();
    let enabled = !chart.samples.is_empty();
    let name = match t.protocol {
        PlotProtocol::Auto => "自动识别",
        PlotProtocol::Text => "文本",
        PlotProtocol::JustFloat => "JustFloat",
    };
    let short_name = if compact && t.protocol == PlotProtocol::Auto {
        "自动"
    } else {
        name
    };
    let mut bar = line()
        .key("plot-toolbar")
        .h(33.)
        .gap(if compact { 1. } else { 4. })
        .px(if compact { 4. } else { 9. });
    if !compact {
        bar = bar
            .child(glyph(&WAVE, 16., p.traces[0]))
            .child(bold("实时波形").color(c(p.text)));
    }
    let window_label = format!("{} 点", t.limit());
    bar = bar
        .child(
            button("protocol", format!("解析协议 {name}"), protocol_open)
                .h(24.)
                .px(if compact { 4. } else { 6. })
                .gap(if compact { 2. } else { 3. })
                .radius(5.)
                .fill(c(INPUT))
                .border(1., c(if protocol_open { ACCENT } else { BORDER }))
                .help("选择波形解析协议 · 自动识别 / 文本 / JustFloat")
                .child(small(short_name, p.text))
                .child(glyph(
                    &CHEVRON_DOWN,
                    12.,
                    if protocol_open { ACCENT } else { p.soft },
                ))
                .on_press(|s: &mut Workbench| {
                    s.model.shell.popup =
                        if matches!(s.model.shell.popup, Some(Popup::PlotProtocol)) {
                            None
                        } else {
                            Some(Popup::PlotProtocol)
                        };
                }),
        )
        .child(
            icon(p, "zoom-out", "缩小，扩大采样窗口", &MINUS, false)
                .on_press(|s: &mut Workbench| s.model.tab_mut().trace.zoom_at(false, 1.)),
        )
        .child(
            button(
                "plot-window",
                format!("采样窗口 {window_label}"),
                window_open,
            )
            .h(24.)
            .px(if compact { 4. } else { 6. })
            .gap(if compact { 2. } else { 3. })
            .radius(5.)
            .fill(c(INPUT))
            .border(1., c(if window_open { ACCENT } else { BORDER }))
            .help("选择采样窗口点数")
            .child(code(&window_label, p.text))
            .child(glyph(
                &CHEVRON_DOWN,
                12.,
                if window_open { ACCENT } else { p.soft },
            ))
            .on_press(|s: &mut Workbench| {
                s.model.shell.popup = if matches!(s.model.shell.popup, Some(Popup::PlotWindow)) {
                    None
                } else {
                    Some(Popup::PlotWindow)
                };
            }),
        )
        .child(
            icon(p, "zoom-in", "放大，缩小采样窗口", &ZOOM, false)
                .on_press(|s: &mut Workbench| s.model.tab_mut().trace.zoom_at(true, 1.)),
        )
        .child(
            control(p, "plot-tail", "返回最新采样", t.historical())
                .size(24., 24.)
                .px(0.)
                .help("回到最新采样并恢复实时显示")
                .child(glyph(
                    &FOLLOW,
                    14.,
                    if t.historical() { p.warning } else { p.soft },
                ))
                .on_press(|s: &mut Workbench| s.model.tab_mut().trace.resume()),
        );
    let scale = chart.scale;
    let active = t.scope.panel != Panel::Closed || t.scope.manual.is_some();
    let settings = if width < 585. {
        icon(p, "plot-settings", "量程和通道设置", &MORE, active)
    } else {
        control(p, "plot-settings", "量程和通道设置", active)
            .child(glyph(&MORE, 15., p.accent))
            .child(small(
                if t.scope.manual.is_some() {
                    "手动量程"
                } else {
                    "自动量程"
                },
                p.soft,
            ))
    };
    bar = bar.child(settings.on_press(move |s: &mut Workbench, tx: &mut Tx| {
        let trace = &mut s.model.tab_mut().trace;
        if trace.scope.panel == Panel::Closed {
            trace.open_range(scale);
        } else {
            trace.scope.panel = Panel::Closed;
        }
        tx.instant();
    }));
    if width >= 680. && enabled {
        bar = bar.child(
            caption(p, "plot-channels", "通道", t.scope.panel == Panel::Channels).on_press(
                |s: &mut Workbench, tx: &mut Tx| {
                    tx.instant();
                    let panel = &mut s.model.tab_mut().trace.scope.panel;
                    *panel = if *panel == Panel::Channels {
                        Panel::Closed
                    } else {
                        Panel::Channels
                    };
                },
            ),
        );
    }
    if t.limited {
        bar = bar.child(
            glyph(&ALERT, 15., p.warning)
                .key("plot-limit")
                .help(format!("部分波形通道已忽略。每帧和每组波形最多 {MAX_PLOT_CHANNELS} 个通道，名称最多 {MAX_CHANNEL_NAME_BYTES} 字节。原始数据不受影响，可清图重新识别。"))
        );
        if width >= 820. {
            bar = bar.child(small("通道受限", p.warning));
        }
    } else if width >= 820. && enabled {
        bar = bar.child(small(
            if frozen {
                "已冻结"
            } else if t.historical() {
                "历史窗口"
            } else {
                "实时"
            },
            if frozen || t.historical() {
                p.warning
            } else {
                p.traces[0]
            },
        ));
    }
    bar.child(spacer())
        .child(export(p, false, enabled))
        .child(export(p, true, enabled))
        .child(
            icon(
                p,
                "pause-plot",
                if frozen {
                    "恢复最新波形"
                } else {
                    "冻结波形，后台继续接收"
                },
                if frozen { &PLAY } else { &PAUSE },
                frozen,
            )
            .on_press(|s: &mut Workbench| s.model.tab_mut().trace.pause()),
        )
        .child(
            icon(p, "clear-plot", "清空波形", &CLEAR, false).on_press(|s: &mut Workbench| {
                s.dispatch(Action::ClearPlot);
                if s.model.tab().trace.series.samples.is_empty() {
                    s.model.tab_mut().trace.reset_plot_view();
                }
            }),
        )
        .child(
            icon(p, "hide-plot", "收起波形", &CLOSE, false)
                .on_press(|s: &mut Workbench| s.dispatch(Action::SetPlot(false))),
        )
}

fn range_controls(t: &Trace, p: Palette, width: f32) -> El {
    let valid = t.draft_range().is_some();
    let mut bar = row().center_y().gap(4.);
    for (i, (name, key)) in [("下限", "plot-y-min"), ("上限", "plot-y-max")]
        .into_iter()
        .enumerate()
    {
        if width >= 560. {
            bar = bar.child(small(name, p.muted));
        } else if i == 1 {
            bar = bar.child(code("~", p.muted));
        }
        bar = bar.child(
            field(key, &t.scope.limits[i], name)
                .label(name)
                .w(if width > 490. { 112. } else { 78. })
                .h(24.)
                .px(5.)
                .font(CODE)
                .fill(c(p.plot))
                .color(c(p.text))
                .border(1., c(if valid { p.border } else { p.error }))
                .on_edit(move |s: &mut Workbench| &mut s.model.tab_mut().trace.scope.limits[i])
                .on_submit(|s: &mut Workbench, tx| {
                    tx.instant();
                    s.model.tab_mut().trace.apply_range();
                }),
        );
    }
    bar = bar
        .child(
            caption(p, "plot-y-apply", "应用", valid)
                .help("输入有限数值，下限须小于上限")
                .on_press(|s: &mut Workbench, tx: &mut Tx| {
                    tx.instant();
                    s.model.tab_mut().trace.apply_range();
                }),
        )
        .child(
            caption(p, "plot-y-auto", "自动", t.scope.manual.is_none()).on_press(
                |s: &mut Workbench, tx: &mut Tx| {
                    tx.instant();
                    let scope = &mut s.model.tab_mut().trace.scope;
                    scope.manual = None;
                    scope.panel = Panel::Closed;
                },
            ),
        );
    if !valid && width >= 640. {
        bar = bar.child(small("下限须小于上限", p.error));
    }
    bar
}

fn channel_controls(chart: &Chart, width: f32) -> El {
    let p = chart.colors;
    let i = chart.selected;
    let Some(ch) = chart.channels.get(i) else {
        return small("等待通道", p.muted);
    };
    let count = chart.channels.len();
    let mut bar = row().center_y().gap(2.).child(
        control(p, "plot-next-channel", "切换设置通道", false)
            .help(format!("{} · 点击切换通道", ch.name))
            .child(code(ch.name, ch.color).max_w(if width >= 600. { 112. } else { 41. }))
            .child(glyph(&CHEVRON_DOWN, 11., p.muted))
            .on_press(move |s: &mut Workbench| {
                s.model.tab_mut().trace.scope.selected = (i + 1) % count
            }),
    );
    for (index, color) in p.traces.into_iter().enumerate() {
        let selected = ch.color == color;
        bar = bar.child(
            control(p, format!("plot-color-{index}"), "设置曲线颜色", selected)
                .size(18., 22.)
                .px(0.)
                .child(
                    el().size(12., 12.)
                        .radius(6.)
                        .fill(c(color))
                        .border(1.5, c(if selected { p.text } else { color })),
                )
                .on_press(move |s: &mut Workbench| {
                    s.model
                        .tab_mut()
                        .trace
                        .edit_style(i, |style| style.color = Some(index));
                }),
        );
    }
    bar = bar.child(
        caption(
            p,
            "plot-thick",
            if width < 460. { "粗" } else { "加粗" },
            ch.thick,
        )
        .on_press(move |s: &mut Workbench| {
            s.model
                .tab_mut()
                .trace
                .edit_style(i, |style| style.thick = !style.thick);
        }),
    );
    let solo = chart
        .channels
        .iter()
        .enumerate()
        .all(|(idx, c)| c.on == (idx == i));
    bar.child(
        caption(p, "plot-solo", if solo { "全部" } else { "独显" }, solo)
            .help("只显示此通道或恢复全部通道")
            .on_press(move |s: &mut Workbench| {
                let trace = &mut s.model.tab_mut().trace;
                trace.hidden = if solo {
                    Vec::new()
                } else {
                    (0..count).filter(|&ch| ch != i).collect()
                };
            }),
    )
}

pub(super) fn settings(t: &Trace, chart: &Chart, width: f32) -> El {
    let p = chart.colors;
    let scale = chart.scale;
    let range = t.scope.panel == Panel::Range;
    let switch = if range { "通道" } else { "量程" };
    line()
        .key("plot-options")
        .h(30.)
        .gap(4.)
        .px(5.)
        .child(caption(p, "plot-options-switch", switch, false).on_press(
            move |s: &mut Workbench, tx: &mut Tx| {
                tx.instant();
                let trace = &mut s.model.tab_mut().trace;
                if range {
                    trace.scope.panel = Panel::Channels;
                } else {
                    trace.open_range(scale);
                }
            },
        ))
        .child(
            row()
                .min_w(0.)
                .grow(1.)
                .h_full()
                .center_y()
                .scroll_x()
                .child(if range {
                    range_controls(t, p, width)
                } else {
                    channel_controls(chart, width)
                }),
        )
        .child(
            icon(p, "plot-options-close", "关闭设置", &CLOSE, false).on_press(
                |s: &mut Workbench, tx: &mut Tx| {
                    tx.instant();
                    s.model.tab_mut().trace.scope.panel = Panel::Closed;
                },
            ),
        )
}

pub(super) fn legend(t: &Trace, chart: &Chart, width: f32) -> El {
    let p = chart.colors;
    let mut entries = row()
        .scroll_x()
        .min_w(0.)
        .grow(1.)
        .h_full()
        .gap(4.)
        .center_y();
    for (ch, channel) in chart.channels.iter().enumerate() {
        let color = if channel.on { channel.color } else { p.muted };
        let info = format!("{} · {} · 点击显示或隐藏", channel.name, channel.summary());
        let active = ch == chart.selected && t.scope.panel == Panel::Channels;
        entries = entries.child(
            row()
                .key(format!("plot-entry-{ch}"))
                .center_y()
                .gap(0.)
                .child(
                    control(p, format!("channel-color-{ch}"), "通道设置", active)
                        .help("设置通道颜色、粗细或独显")
                        .size(17., 23.)
                        .px(0.)
                        .child(dot(color).size(9., 9.))
                        .on_press(move |s: &mut Workbench, tx: &mut Tx| {
                            tx.instant();
                            let scope = &mut s.model.tab_mut().trace.scope;
                            scope.selected = ch;
                            scope.panel = if active {
                                Panel::Closed
                            } else {
                                Panel::Channels
                            };
                        }),
                )
                .child(
                    control(p, format!("channel-{ch}"), channel.name, false)
                        .help(info)
                        .px(3.)
                        .child(
                            code(channel.name, if channel.on { p.soft } else { p.muted })
                                .max_w(98.),
                        )
                        .child(code(
                            if channel.on {
                                reading(channel.current)
                            } else {
                                "隐藏".into()
                            },
                            color,
                        ))
                        .on_press(move |s: &mut Workbench| s.model.tab_mut().trace.toggle(ch)),
                ),
        );
    }
    let mut legend = line().key("legend").h(29.).px(7.).child(entries);
    if width >= 460. {
        legend = legend.child(code(
            format!("{} / {}", chart.samples.len(), t.visible().samples.len()),
            p.muted,
        ));
    }
    legend
}

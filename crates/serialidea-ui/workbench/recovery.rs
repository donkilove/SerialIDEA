//! The fallback deliberately avoids the normal workbench tree and serial data.
use crate::{Workbench, components::*, theme::*};
use rune::{Cx, El, PanicReport, Tx, col, row};

#[derive(Clone, Copy)]
pub(super) enum Suspension {
    Unconfirmed,
    Stopped,
}

impl Workbench {
    pub fn suspend(&mut self) {
        // Mark the state before invoking the driver. If cleanup itself panics,
        // the fallback must not offer to reconnect an unconfirmed session.
        self.model.shell.recovery = Some(Suspension::Unconfirmed);
        if self.driver.suspend(&mut self.model) {
            self.model.shell.recovery = Some(Suspension::Stopped);
        }
    }
}

fn diagnostic(report: &PanicReport) -> String {
    // Panic payloads and element keys can contain user data. Keep the phase
    // and source basename for triage, without copying paths or serial bytes.
    let source = report
        .location()
        .and_then(|p| p.rsplit(['/', '\\']).next())
        .unwrap_or("未知位置");
    format!(
        "SerialIDEA {}  ·  {:?}  ·  {}  ·  第 {} 次",
        env!("CARGO_PKG_VERSION"),
        report.phase(),
        source,
        report.count()
    )
}

pub fn recovery_view(state: &Workbench, report: &PanicReport, cx: &mut Cx<Workbench>) -> El {
    themed(state.model.shell.light, cx, |_| {
        let details = diagnostic(report);
        let caption = if report.is_repeat() {
            "工作台再次遇到错误，请关闭窗口后重新启动"
        } else {
            "工作台遇到错误"
        };
        let stopped = matches!(state.model.shell.recovery, Some(Suspension::Stopped));
        let message = if stopped {
            "已断开串口。重新显示后不会自动连接或发送。"
        } else {
            "部分连接未确认关闭，请检查设备后退出程序。"
        };
        let mut controls = row().gap(8.).child(
            pill("copy-diagnostic", "复制诊断信息", false)
                .border(1., c(BORDER))
                .on_press(move |_: &mut Workbench, tx: &mut Tx| tx.copy(details.clone())),
        );
        if stopped && !report.is_repeat() && !state.model.tabs.is_empty() {
            controls = controls.child(pill("recover-workbench", "重新显示工作台", true).on_press(
                |s: &mut Workbench, tx: &mut Tx| {
                    let light = s.model.shell.light;
                    s.model.shell = Default::default();
                    s.model.shell.light = light;
                    s.model.note = "已停止所有连接，请检查串口和发送内容后手动连接。".into();
                    tx.instant();
                    tx.recover_panic();
                },
            ));
        }
        controls = controls.child(
            pill("close-fallback", "退出程序", false)
                .border(1., c(BORDER))
                .on_press(|_: &mut Workbench, tx: &mut Tx| tx.close_window()),
        );
        col()
            .key("recovery")
            .role("alert")
            .fill(c(BG))
            .w_full()
            .h_full()
            .child(
                row()
                    .h(44.)
                    .w_full()
                    .px(14.)
                    .window_drag()
                    .child(bold("SerialIDEA")),
            )
            .child(
                col().w_full().grow(1.).center().child(
                    col()
                        .w(540.)
                        .gap(14.)
                        .padding(24.)
                        .radius(10.)
                        .border(1., c(BORDER))
                        .fill(c(SURFACE))
                        .child(bold(caption))
                        .child(label(message, YELLOW))
                        .child(label("请先检查串口和发送内容，再手动连接。", SOFT))
                        .child(code(diagnostic(report), MUTED))
                        .child(controls),
                ),
            )
    })
}

#![forbid(unsafe_code)]
#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "devtools")),
    windows_subsystem = "windows"
)]

mod driver;
mod events;
mod files;
mod library;
mod preferences;
#[cfg(any(feature = "devtools", test))]
#[path = "../../../tests/scenes/mod.rs"]
mod scenes;
#[cfg(test)]
#[path = "../../../tests/scripts/native.rs"]
mod tests;

use rune::{AppSpec, CpuFirst, Titlebar};
use serialidea_core::simulator::Simulator;
use serialidea_ui::{Action, Workbench};

fn spec() -> AppSpec<Workbench> {
    AppSpec {
        min_size: Some((960., 620.)),
        families: (
            "Segoe UI, Microsoft YaHei UI, Microsoft YaHei, sans-serif",
            "Consolas, Microsoft YaHei UI, ui-monospace",
        ),
        setup: Some(Workbench::setup),
        poll: Some(Workbench::poll),
        on_key: Some(serialidea_ui::key),
        #[cfg(any(feature = "devtools", test))]
        scenes: scenes::SCENES,
        ..AppSpec::without_init("SerialIDEA", (1280., 800.), serialidea_ui::view)
    }
}

fn start_demo(state: &mut Workbench, source: &str) {
    let source = source.to_ascii_uppercase();
    if source == "IDLE" {
        return;
    }
    let all = source == "ALL";
    let mut opened = false;
    for name in Simulator::names().filter(|port| all || port.strip_prefix("SIM:") == Some(&source))
    {
        if opened {
            state.dispatch(Action::New);
        }
        state.dispatch(Action::Choose(name.into()));
        if name == "SIM:AT" {
            state.dispatch(Action::AutoReply);
            if !all {
                state.model.layout.left_panel = Some("autoreply".into());
            }
        }
        if !all && !matches!(name, "SIM:WAVE" | "SIM:FLOAT") {
            state.dispatch(Action::SetPlot(false));
        }
        state.dispatch(Action::Connect);
        opened = true;
    }
    if !opened {
        state.model.note = "模拟源可选 wave、fast、at、loop、float、all 或 idle".into();
    } else if all {
        state.dispatch(Action::Switch(0));
    }
}

fn initial_state(args: &mut Vec<String>) -> Workbench {
    let mut demo = None;
    args.retain(|v| {
        if v == "--simulate" {
            demo = Some("wave".to_owned());
        } else if let Some(name) = v.strip_prefix("--simulate=") {
            demo = Some(name.to_owned());
        } else {
            return true;
        }
        false
    });
    let isolated = demo.is_some()
        || args.iter().any(|v| {
            matches!(
                v.split('=').next().unwrap_or_default(),
                "--scene"
                    | "--snap"
                    | "--tree"
                    | "--script"
                    | "--window-script"
                    | "--trace"
                    | "--inspect-socket"
                    | "--realtime"
                    | "--frames"
                    | "--strip"
                    | "--video"
                    | "--desktop"
                    | "--out"
            )
        });
    let mut state = driver::workbench(isolated);
    if let Some(source) = demo
        && !args
            .iter()
            .any(|v| v == "--scene" || v.starts_with("--scene="))
    {
        start_demo(&mut state, &source);
    }
    state
}

fn main() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let state = initial_state(&mut args);
    let layout = state.model.layout.clone();
    let cpu = if cfg!(feature = "gpu") {
        CpuFirst::Auto
    } else {
        CpuFirst::Only
    };
    let mut app = spec()
        .with_state(state)
        .args(args)
        .titlebar(Titlebar::new(44.))
        .ambient_fps(30.)
        .unfocused_fps(10.)
        .cpu_first(cpu);
    if let (Some(w), Some(h), Some(x), Some(y)) = (
        layout.window_width,
        layout.window_height,
        layout.window_x,
        layout.window_y,
    ) {
        // The existing Windows layout file stores physical pixels, including negative monitor coordinates.
        app = app.window_placement(rune::WindowPlacement {
            position: (x, y),
            content_size: (w, h),
            scale: 1.,
            maximized: layout.window_maximized,
            ..Default::default()
        });
    } else {
        app = app.centered().maximized(layout.window_maximized);
    }
    app.on_placement(|s, p, _| {
        let l = &mut s.model.layout;
        l.window_maximized = p.maximized;
        if !p.minimized && !p.maximized && !p.full_screen {
            l.window_width = Some(p.content_size.0);
            l.window_height = Some(p.content_size.1);
            l.window_x = Some(p.position.0);
            l.window_y = Some(p.position.1);
        }
        false
    })
    .on_close(|s, _| s.dispatch(Action::Save))
    .run();
}

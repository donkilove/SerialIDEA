#![forbid(unsafe_code)]
#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "devtools")),
    windows_subsystem = "windows"
)]

mod driver;
mod events;
mod files;
mod image_export;
mod library;
mod preferences;
mod replay;
#[cfg(any(feature = "devtools", test))]
#[path = "../../../tests/scenes/mod.rs"]
mod scenes;
#[cfg(test)]
#[path = "../../../tests/scripts/native.rs"]
mod tests;

use rune::{AppSpec, CpuFirst, Titlebar};
use serialidea_core::settings::WorkbenchLayout;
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
    let source = source.strip_prefix("SIM:").unwrap_or(&source);
    let all = source == "ALL";
    let mut opened = false;
    for name in Simulator::names().filter(|port| {
        if all {
            Simulator::standard_names().any(|name| name == *port)
        } else {
            port.strip_prefix("SIM:") == Some(source)
        }
    }) {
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
        let names = Simulator::names()
            .map(|name| name.trim_start_matches("SIM:").to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("、");
        state.model.note = format!("模拟源可选 {names}、all 或 idle");
    } else if all {
        state.dispatch(Action::Switch(0));
    }
}

fn initial_state(args: &mut Vec<String>) -> Workbench {
    let mut demo = None;
    let mut replay = None;
    let mut wants_path = false;
    args.retain(|v| {
        if wants_path && !v.starts_with("--") {
            wants_path = false;
            replay = Some(v.clone());
        } else if v == "--replay" {
            wants_path = true;
            replay = Some(String::new());
        } else if let Some(path) = v.strip_prefix("--replay=") {
            replay = Some(path.to_owned());
            wants_path = false;
        } else if v == "--simulate" {
            demo = Some("wave".to_owned());
        } else if let Some(name) = v.strip_prefix("--simulate=") {
            demo = Some(name.to_owned());
        } else {
            return true;
        }
        false
    });
    let isolated = demo.is_some()
        || replay.is_some()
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
    let scene = args.iter().enumerate().find_map(|(index, arg)| {
        if arg == "--scene" {
            Some(args.get(index + 1).map_or("", String::as_str))
        } else {
            arg.strip_prefix("--scene=")
        }
    });
    if let Some(name) = scene {
        // Rune selects the caption colors before applying the fixture. Match
        // its initial chrome to the light scenes before building the window.
        state.model.shell.light = name == "light" || name.starts_with("light-");
    } else if let Some(path) = replay {
        state.dispatch(Action::Choose("SIM:REPLAY".into()));
        state.dispatch(Action::SetPlot(false));
        if path.is_empty() {
            state.model.note = "请用 --replay 指定 RX 原始抓包文件".into();
        } else {
            let id = state.model.tab().id.clone();
            state.dispatch(Action::LoadReplay(id, path.into(), true));
        }
    } else if let Some(source) = demo {
        start_demo(&mut state, &source);
    }
    state
}

fn centered_options(layout: &WorkbenchLayout) -> rune::WindowOptions {
    // Older layouts can contain the physical size without either coordinate.
    // Do not reinterpret those pixels as logical points on high-DPI displays.
    let mut options = rune::WindowOptions::default();
    options.physical_size = layout.window_width.zip(layout.window_height);
    options
}

fn remember_placement(layout: &mut WorkbenchLayout, p: rune::WindowPlacement) {
    if p.full_screen {
        return;
    }
    if !p.minimized {
        layout.window_maximized = p.maximized;
    }
    let frame = if p.minimized || p.maximized {
        p.restore
    } else {
        Some((p.position, p.content_size))
    };
    if let Some(((x, y), (w, h))) = frame
        && w > 0
        && h > 0
    {
        layout.window_width = Some(w);
        layout.window_height = Some(h);
        layout.window_x = Some(x);
        layout.window_y = Some(y);
    }
}

fn recoverable(app: rune::App<Workbench>) -> rune::App<Workbench> {
    app.recover_panics_with(serialidea_ui::workbench::recovery::recovery_view)
        .capture_panic_location(true)
        .on_panic(|s, _, _| s.suspend())
}

fn main() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let state = initial_state(&mut args);
    let scheme = if state.model.shell.light {
        rune::ColorScheme::Light
    } else {
        rune::ColorScheme::Dark
    };
    let layout = state.model.layout.clone();
    let cpu = if cfg!(feature = "gpu") {
        CpuFirst::Auto
    } else {
        CpuFirst::Only
    };
    let app = spec().with_state(state);
    // Automation must surface the original panic to the scene runner.
    let app = if cfg!(feature = "devtools") {
        app
    } else {
        recoverable(app)
    };
    let mut app = app
        .args(args)
        .color_scheme(scheme)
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
        app = app
            .window_options(centered_options(&layout))
            .centered()
            .maximized(layout.window_maximized);
    }
    app.on_placement(|s, p, _| {
        remember_placement(&mut s.model.layout, p);
        false
    })
    .on_close(|s, _| s.dispatch(Action::Save))
    .run();
}

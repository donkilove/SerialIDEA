mod commands;

use serialidea_core::session::SessionManager;
use serialidea_core::settings::{self, WorkbenchLayout};
use std::sync::Mutex;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WindowEvent};

fn position_visible_on_monitors(
    window: &tauri::WebviewWindow,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return false;
    };
    if monitors.is_empty() {
        return false;
    }
    let center_x = x.saturating_add((w / 2) as i32);
    let center_y = y.saturating_add((h / 2) as i32);
    monitors.iter().any(|m| {
        let pos = m.position();
        let size = m.size();
        center_x >= pos.x
            && center_x < pos.x.saturating_add(size.width as i32)
            && center_y >= pos.y
            && center_y < pos.y.saturating_add(size.height as i32)
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_layout = settings::load_layout();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(SessionManager::default())
        .manage(Mutex::new(initial_layout.clone()))
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                if let (Some(w), Some(h)) =
                    (initial_layout.window_width, initial_layout.window_height)
                    && w >= 960
                    && h >= 620
                {
                    let _ = window.set_size(PhysicalSize::new(w, h));
                    if let (Some(x), Some(y)) = (initial_layout.window_x, initial_layout.window_y)
                        && position_visible_on_monitors(&window, x, y, w, h)
                    {
                        let _ = window.set_position(PhysicalPosition::new(x, y));
                    }
                }
                if initial_layout.window_maximized {
                    let _ = window.maximize();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            let state = window.state::<Mutex<WorkbenchLayout>>();
            match event {
                WindowEvent::Resized(size) => {
                    let maximized = window.is_maximized().unwrap_or(false);
                    let minimized = window.is_minimized().unwrap_or(false);
                    if !minimized && let Ok(mut guard) = state.lock() {
                        guard.window_maximized = maximized;
                        if !maximized && size.width >= 960 && size.height >= 620 {
                            guard.window_width = Some(size.width);
                            guard.window_height = Some(size.height);
                        }
                    }
                }
                WindowEvent::Moved(pos) => {
                    let maximized = window.is_maximized().unwrap_or(false);
                    let minimized = window.is_minimized().unwrap_or(false);
                    if !maximized
                        && !minimized
                        && pos.x > -30000
                        && pos.y > -30000
                        && let Ok(mut guard) = state.lock()
                    {
                        guard.window_x = Some(pos.x);
                        guard.window_y = Some(pos.y);
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    if let Ok(guard) = state.lock() {
                        let _ = settings::save_layout(&guard);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_ports,
            commands::subscribe_ports,
            commands::load_settings,
            commands::save_settings,
            commands::load_commands,
            commands::save_commands,
            commands::load_highlights,
            commands::save_highlights,
            commands::highlight_texts,
            commands::load_auto_replies,
            commands::save_auto_replies,
            commands::load_sequences,
            commands::save_sequences,
            commands::load_layout,
            commands::save_panel_layout,
            commands::connect_session,
            commands::set_session_auto_reconnect,
            commands::disconnect_session,
            commands::close_session,
            commands::preview_payload,
            commands::send_payload,
            commands::start_auto_send,
            commands::stop_auto_send,
            commands::inspect_bytes,
            commands::validate_match_pattern,
            commands::validate_highlight_pattern,
            commands::set_modem_line,
            commands::set_framing,
            commands::send_file,
            commands::cancel_file,
            commands::start_capture,
            commands::stop_capture,
            commands::clear_session_log,
            commands::configure_plotter,
            commands::clear_plotter,
            commands::export_plotter_csv,
            commands::set_session_encoding,
            commands::set_session_auto_reply,
            commands::reset_auto_reply_hits,
            commands::start_sequence,
            commands::stop_sequence,
            commands::load_text_file,
            commands::save_text_file,
            commands::get_log_snapshot,
            commands::export_log,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SerialIDEA");
}

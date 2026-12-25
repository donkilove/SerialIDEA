mod commands;
pub mod core;

use crate::core::session::SessionManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(SessionManager::default())
        .invoke_handler(tauri::generate_handler![
            commands::list_ports,
            commands::load_settings,
            commands::save_settings,
            commands::load_commands,
            commands::save_commands,
            commands::load_highlights,
            commands::save_highlights,
            commands::load_auto_replies,
            commands::save_auto_replies,
            commands::load_sequences,
            commands::save_sequences,
            commands::connect_session,
            commands::disconnect_session,
            commands::close_session,
            commands::preview_payload,
            commands::send_payload,
            commands::set_modem_line,
            commands::set_framing,
            commands::send_file,
            commands::cancel_file,
            commands::start_capture,
            commands::stop_capture,
            commands::clear_session_log,
            commands::load_text_file,
            commands::save_text_file,
            commands::get_log_snapshot,
            commands::export_log,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ComTester");
}

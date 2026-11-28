//! MMPlayer — точка входа бэкенда: инициализация БД, регистрация команд.

pub mod audio;
mod commands;
mod db;
pub mod dsp;
mod indexer;
mod state;

use state::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // БД живёт в профиле приложения: %APPDATA%/com.pepesugar.mmplayer.
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("не удалось получить каталог данных приложения");
            std::fs::create_dir_all(&data_dir)
                .expect("не удалось создать каталог данных приложения");
            let conn = db::open_at(&data_dir.join("mmplayer.db"))
                .expect("не удалось открыть/инициализировать БД");
            app.manage(AppState::new(conn));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::greet,
            commands::list_folders,
            commands::add_folder,
            commands::remove_folder,
            commands::scan_folder,
            commands::list_tracks,
            commands::search_tracks,
            commands::library_stats,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

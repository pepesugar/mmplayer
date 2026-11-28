//! Тонкий слой Tauri-команд: валидация входа, маппинг ошибок в `String`.
//! Вся логика живёт в `db` и `indexer`.

use crate::db::{self, Folder, TrackItem};
use crate::indexer::{self, ScanResult};
use crate::state::AppState;
use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager, State};

/// Максимальное число треков, отдаваемых за один запрос списка/поиска.
const TRACKS_LIMIT: i64 = 5000;

fn with_conn<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    let guard = state
        .db
        .lock()
        .map_err(|_| "БД заблокирована другим потоком".to_string())?;
    f(&guard)
}

/// Список папок фонотеки.
#[tauri::command]
pub fn list_folders(state: State<'_, AppState>) -> Result<Vec<Folder>, String> {
    with_conn(&state, |conn| {
        db::list_folders(conn).map_err(|e| e.to_string())
    })
}

/// Добавить папку фонотеки (путь должен существовать).
#[tauri::command]
pub fn add_folder(state: State<'_, AppState>, path: String) -> Result<Folder, String> {
    with_conn(&state, |conn| {
        db::add_folder(conn, &path, true).map_err(|e| e.to_string())
    })
}

/// Удалить папку из списка (треки остаются в БД).
#[tauri::command]
pub fn remove_folder(state: State<'_, AppState>, folder_id: i64) -> Result<(), String> {
    with_conn(&state, |conn| {
        db::remove_folder(conn, folder_id).map_err(|e| e.to_string())
    })
}

/// Просканировать одну папку фонотеки и обновить БД.
/// Выполняется в отдельном потоке (spawn_blocking), прогресс — событиями
/// `scan-progress` ({ folderId, processed, total }).
#[tauri::command]
pub async fn scan_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: i64,
) -> Result<ScanResult, String> {
    // Клонируем путь БД и настройки папки, чтобы не держать мьютекс
    // во время долгого сканирования.
    let db_path = {
        let guard = state
            .db
            .lock()
            .map_err(|_| "БД заблокирована другим потоком".to_string())?;
        guard
            .path()
            .map(|p| p.to_string())
            .ok_or_else(|| "путь БД недоступен".to_string())?
    };
    let folder = with_conn(&state, |conn| db::get_folder(conn, folder_id).map_err(|e| e.to_string()))?;
    let root = std::path::PathBuf::from(&folder.path);
    let recursive = folder.recursive;

    let result = tauri::async_runtime::spawn_blocking(move || -> Result<ScanResult, String> {
        let mut conn =
            db::open_at(std::path::Path::new(&db_path)).map_err(|e| e.to_string())?;
        let emitter = |processed: usize, total: usize| {
            let _ = app.emit(
                "scan-progress",
                serde_json::json!({ "folderId": folder_id, "processed": processed, "total": total }),
            );
        };
        let result = indexer::scan_folder(&mut conn, &root, recursive, &emitter);
        if let Ok(_) = result {
            if let Err(e) = db::set_folder_last_scan(&conn, folder_id) {
                eprintln!("не удалось обновить last_scan_at: {e}");
            }
        }
        result
    })
    .await
    .map_err(|e| format!("поток сканирования упал: {e}"))??;

    Ok(result)
}

/// Список треков фонотеки (для страницы фонотеки).
#[tauri::command]
pub fn list_tracks(state: State<'_, AppState>) -> Result<Vec<TrackItem>, String> {
    with_conn(&state, |conn| {
        db::list_tracks(conn, TRACKS_LIMIT).map_err(|e| e.to_string())
    })
}

/// Полнотекстовый поиск по фонотеке (FTS5).
#[tauri::command]
pub fn search_tracks(state: State<'_, AppState>, query: String) -> Result<Vec<TrackItem>, String> {
    with_conn(&state, |conn| {
        db::search_tracks(conn, &query, TRACKS_LIMIT).map_err(|e| e.to_string())
    })
}

/// Число треков в библиотеке (для статистики на экране настроек).
#[tauri::command]
pub fn library_stats(state: State<'_, AppState>) -> Result<u64, String> {
    with_conn(&state, |conn| {
        conn.query_row("SELECT COUNT(*) FROM tracks", [], |r| {
            let n: i64 = r.get(0)?;
            Ok(n as u64)
        })
        .map_err(|e| e.to_string())
    })
}

/// Тестовая команда из шаблона — оставлена для проверки связи фронт/бэк.
#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Привет, {name}! Связь с бэкендом работает.")
}

#[allow(dead_code)]
fn _compile_check(app: &AppHandle) {
    // Убеждаемся, что trait Emitter и Manager доступны в этом модуле.
    let _ = app.path();
}

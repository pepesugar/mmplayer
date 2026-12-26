//! Тонкий слой Tauri-команд: валидация входа, маппинг ошибок в `String`.
//! Вся логика живёт в `db`, `indexer` и `audio::player`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::audio::player::{PlaybackState, PlayerEvent, PlayerHandle, PlayerSnapshot};
use crate::audio::queue::{QueueItem, QueueSnapshot};
use crate::audio::RepeatMode;
use crate::db::mixes::MixItem;
use crate::db::{self, Folder, PlayEvent, PlaylistItem, TrackItem};
use crate::dsp::vst::{VstChainState, VstPluginSpec, VST_CHAIN_SETTINGS_KEY};
use crate::dsp::DspState;
use crate::indexer::{self, ScanResult};
use crate::lyrics;
use crate::state::{AppState, ScanGuard};
use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager, State};

/// Отрицательный LIMIT в SQLite означает отсутствие ограничения: список
/// фонотеки и FTS-поиск отдают все подходящие треки (фронтенд виртуализирует
/// длинные списки, а неполная выдача ломала поиск/альбомы на больших библиотеках).
const TRACKS_LIMIT: i64 = -1;

/// Период цикла emitter-потока: дренаж `take_event` + тикер прогресса ≈10 Гц.
const EMITTER_TICK: Duration = Duration::from_millis(100);

/// Порог частичного прослушивания при ручном переключении, мс (спека фазы 3):
/// меньше отыграно — событие в БД не пишется вовсе.
const PARTIAL_SWITCH_MIN_MS: i64 = 30_000;

/// Бюджет завершения emitter-потока при выходе приложения.
const EMITTER_EXIT_BUDGET: Duration = Duration::from_millis(500);

/// Бюджет flush потока-писателя play_events при выходе (спека: ≤2 с в exit-пути).
const WRITER_FLUSH_BUDGET: Duration = Duration::from_millis(2000);
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsPayload {
    pub track_id: i64,
    pub source: String,
    pub is_synced: bool,
    pub offset_ms: i64,
    pub lines: Vec<lyrics::LyricLine>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrackAudioInfo {
    pub track_id: i64,
    pub codec: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

/// Сведения о треке из библиотеки для экрана «Свойства трека».
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackLibraryInfo {
    pub path: String,
    pub title: String,
    pub artist_name: String,
    pub artists: Vec<String>,
    pub album_title: String,
    pub album_artist_name: String,
    pub year: Option<i64>,
    pub disc_number: Option<i64>,
    pub track_number: Option<i64>,
    pub format: String,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub duration_ms: i64,
    pub file_size: Option<i64>,
    pub mtime_ms: Option<i64>,
    pub added_at: String,
    pub play_count: i64,
    pub total_played_ms: i64,
    pub last_played_at: Option<String>,
    pub rating: i64,
    pub available: bool,
    pub genres: Vec<String>,
    /// ReplayGain из тегов (дБ / линейный peak); `None` — тега нет.
    pub rg_track_gain_db: Option<f64>,
    pub rg_album_gain_db: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_peak: Option<f64>,
    pub lyrics_source: Option<String>,
    pub lyrics_synced: bool,
    pub lyrics_offset_ms: i64,
}

/// Полные свойства трека: библиотечные данные, параметры файла и теговые блоки.
/// `file` = `None` при ошибке чтения файла, причина остаётся в `file_error`.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackProperties {
    pub track_id: i64,
    pub library: TrackLibraryInfo,
    pub file: Option<indexer::properties::TrackFileProperties>,
    pub file_error: Option<String>,
}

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

/// Удалить папку из списка вместе с её индексом: треки папки (включая
/// недоступные), осиротевшие альбомы и исполнители, кэш обложек.
#[tauri::command]
pub fn remove_folder(state: State<'_, AppState>, folder_id: i64) -> Result<(), String> {
    state.check_not_scanning()?;
    let cover_paths = with_conn(&state, |conn| {
        db::remove_folder(conn, folder_id)
            .map(|covers| {
                covers
                    .into_iter()
                    .map(std::path::PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .map_err(|e| e.to_string())
    })?;
    delete_cover_files(cover_paths);
    Ok(())
}

/// Полный сброс фонотеки: треки, альбомы, исполнители, жанры, избранное,
/// история прослушиваний, папки и состояние плеера. Плейлисты остаются
/// пустыми оболочками, настройки и EQ-пресеты не трогаются.
#[tauri::command]
pub fn reset_library(state: State<'_, AppState>, app: AppHandle) -> Result<(), String> {
    state.check_not_scanning()?;
    // cover_path хранится как абсолютный путь в каталоге covers (см. indexer):
    // каталог нужен только как проверка согласованности.
    let covers_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("не удалось получить каталог данных: {e}"))?
        .join("covers");
    let cover_paths = with_conn(&state, |conn| {
        db::reset_library(conn)
            .map(|covers| {
                covers
                    .into_iter()
                    .filter(|p| std::path::Path::new(p).starts_with(&covers_dir))
                    .map(std::path::PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .map_err(|e| e.to_string())
    })?;
    delete_cover_files(cover_paths);
    Ok(())
}

/// Удалить файлы кэша обложек (best effort: пропуски не прерывают сброс).
fn delete_cover_files(paths: Vec<PathBuf>) {
    for path in paths {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("не удалось удалить обложку {}: {e}", path.display());
            }
        }
    }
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

    // Страж сканирования: на время скана запрещает сброс фонотеки и удаление
    // папок (иначе скан вернул бы только что удалённые треки).
    let _scan_guard = ScanGuard::new(state.scan_in_progress.clone());

    let covers_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("не удалось получить каталог данных: {e}"))?
        .join("covers");
    std::fs::create_dir_all(&covers_dir)
        .map_err(|e| format!("не удалось создать каталог обложек: {e}"))?;

    let result = tauri::async_runtime::spawn_blocking(move || -> Result<ScanResult, String> {
        let mut conn =
            db::open_at(std::path::Path::new(&db_path)).map_err(|e| e.to_string())?;
        let emitter = |processed: usize, total: usize| {
            let _ = app.emit(
                "scan-progress",
                serde_json::json!({ "folderId": folder_id, "processed": processed, "total": total }),
            );
        };
        let result = indexer::scan_folder(&mut conn, &root, recursive, Some(covers_dir.as_path()), &emitter);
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

/// Пользовательский список исключений разделения исполнителей
/// (settings, ключ `artist_split_exceptions`; расширяет встроенный список).
#[tauri::command]
pub fn get_artist_split_exceptions(
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    with_conn(&state, |conn| Ok(db::read_artist_split_exceptions(conn)))
}

/// Сохранить пользовательский список исключений разделения исполнителей.
/// Возвращает нормализованный список (без пустых и дублей, без учёта регистра).
#[tauri::command]
pub fn set_artist_split_exceptions(
    state: State<'_, AppState>,
    exceptions: Vec<String>,
) -> Result<Vec<String>, String> {
    let normalized = normalize_artist_split_exceptions(exceptions);
    with_conn(&state, |conn| {
        db::write_artist_split_exceptions(conn, &normalized)
            .map(|_| normalized.clone())
            .map_err(|e| e.to_string())
    })
}

/// Нормализация списка исключений: trim, удаление пустых и повторов
/// (сравнение без учёта регистра).
pub fn normalize_artist_split_exceptions(exceptions: Vec<String>) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::new();
    for e in exceptions {
        let e = e.trim();
        if e.is_empty()
            || normalized.iter().any(|v| v.eq_ignore_ascii_case(e))
        {
            continue;
        }
        normalized.push(e.to_string());
    }
    normalized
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
fn lyrics_to_payload(track_id: i64, lyrics: lyrics::TrackLyrics) -> LyricsPayload {
    LyricsPayload {
        track_id,
        source: lyrics.source,
        is_synced: lyrics.is_synced,
        offset_ms: 0,
        lines: lyrics.lines,
    }
}

fn load_track_lyrics(
    conn: &rusqlite::Connection,
    track_id: i64,
    path: &std::path::Path,
) -> Result<Option<LyricsPayload>, String> {
    match lyrics::load_lyrics(path) {
        Ok(Some(lyrics)) => {
            let payload = lyrics_to_payload(track_id, lyrics.clone());
            let content = lyrics::format_lrc(&lyrics.lines);
            db::upsert_lyrics(conn, track_id, &lyrics.source, lyrics.is_synced, &content, 0)
                .map_err(|e| e.to_string())?;
            Ok(Some(payload))
        }
        Ok(None) => Ok(None),
        Err(_) => {
            if let Some(cached) = db::get_cached_lyrics(conn, track_id).map_err(|e| e.to_string())? {
                Ok(Some(lyrics_to_payload(track_id, cached)))
            } else {
                Ok(None)
            }
        }
    }
}

/// Загрузить тексты песен для трека: .lrc рядом с файлом, затем встроенные
/// SYLT / Lyrics / UnsyncLyrics. Свежие лирики кэшируются в БД.
#[tauri::command]
pub async fn get_track_lyrics(
    track_id: i64,
    state: tauri::State<'_, crate::state::AppState>,
) -> Result<Option<LyricsPayload>, String> {
    let (db_path, path) = {
        let guard = state
            .db
            .lock()
            .map_err(|_| "БД заблокирована другим потоком".to_string())?;
        let db_path = guard
            .path()
            .map(|p| p.to_string())
            .ok_or_else(|| "путь БД недоступен".to_string())?;
        let path = db::get_track_path(&guard, track_id).map_err(|e| e.to_string())?;
        (db_path, path)
    };
    let Some(path) = path else { return Ok(None); };
    let path_buf = std::path::PathBuf::from(path);

    let result = tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open_at(std::path::Path::new(&db_path)).map_err(|e| e.to_string())?;
        load_track_lyrics(&conn, track_id, &path_buf)
    })
    .await
    .map_err(|e| format!("поток загрузки лириков упал: {e}"))??;
    Ok(result)
}

/// Расчётный битрейт в кбит/с по размеру файла и длительности (фолбэк).
fn estimate_bitrate_kbps(file_size: Option<i64>, duration_ms: i64) -> Option<u32> {
    let size = file_size?;
    if size <= 0 || duration_ms <= 0 {
        return None;
    }
    let kbps = ((size as u128).saturating_mul(8) + (duration_ms as u128 / 2)) / (duration_ms as u128);
    u32::try_from(kbps).ok().filter(|&v| v > 0)
}

fn load_track_audio_info(track_id: i64, row: &db::TrackAudioRow) -> TrackAudioInfo {
    let probed = indexer::probe_audio_info(std::path::Path::new(&row.path));
    let db_sample_rate = row.sample_rate.and_then(|v| u32::try_from(v).ok()).filter(|&v| v > 0);
    let db_bit_depth = row.bit_depth.and_then(|v| u8::try_from(v).ok()).filter(|&v| v > 0);
    let db_channels = row.channels.and_then(|v| u8::try_from(v).ok()).filter(|&v| v > 0);

    let bitrate_kbps = probed
        .as_ref()
        .and_then(|p| p.bitrate_kbps)
        .or_else(|| estimate_bitrate_kbps(row.file_size, row.duration_ms));
    let sample_rate = probed.as_ref().and_then(|p| p.sample_rate).or(db_sample_rate);
    let bit_depth = probed.as_ref().and_then(|p| p.bit_depth).or(db_bit_depth);
    let channels = probed.as_ref().and_then(|p| p.channels).or(db_channels);

    TrackAudioInfo {
        track_id,
        codec: row.format.trim().to_ascii_uppercase(),
        bitrate_kbps,
        sample_rate,
        bit_depth,
        channels,
    }
}

/// Получить технические аудиометаданные трека (кодек, битрейт, частота, разрядность, каналы).
#[tauri::command]
pub async fn get_track_audio_info(
    track_id: i64,
    state: State<'_, AppState>,
) -> Result<Option<TrackAudioInfo>, String> {
    let row = with_conn(&state, |conn| {
        db::get_track_audio_row(conn, track_id).map_err(|e| e.to_string())
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let info = tauri::async_runtime::spawn_blocking(move || load_track_audio_info(track_id, &row))
        .await
        .map_err(|e| format!("поток чтения аудиометаданных упал: {e}"))?;
    Ok(Some(info))
}

fn positive_u32(value: Option<i64>) -> Option<u32> {
    value
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)
}

fn positive_u8(value: Option<i64>) -> Option<u8> {
    value
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v > 0)
}

fn library_info(row: &db::TrackDetailsRow) -> TrackLibraryInfo {
    TrackLibraryInfo {
        path: row.path.clone(),
        title: row.title.clone(),
        artist_name: row.artist_name.clone(),
        artists: row.artists.clone(),
        album_title: row.album_title.clone(),
        album_artist_name: row.album_artist_name.clone(),
        year: row.year,
        disc_number: row.disc_number,
        track_number: row.track_number,
        format: row.format.trim().to_ascii_uppercase(),
        sample_rate: positive_u32(row.sample_rate),
        bit_depth: positive_u8(row.bit_depth),
        channels: positive_u8(row.channels),
        duration_ms: row.duration_ms,
        file_size: row.file_size,
        mtime_ms: row.mtime_ms,
        added_at: row.added_at.clone(),
        play_count: row.play_count,
        total_played_ms: row.total_played_ms,
        last_played_at: row.last_played_at.clone(),
        rating: row.rating,
        available: row.available,
        genres: row.genres.clone(),
        rg_track_gain_db: row.rg_track_gain_db,
        rg_album_gain_db: row.rg_album_gain_db,
        rg_track_peak: row.rg_track_peak,
        rg_album_peak: row.rg_album_peak,
        lyrics_source: row.lyrics_source.clone(),
        lyrics_synced: row.lyrics_synced,
        lyrics_offset_ms: row.lyrics_offset_ms,
    }
}

fn load_track_properties(track_id: i64, row: &db::TrackDetailsRow) -> TrackProperties {
    let library = library_info(row);
    let (file, file_error) =
        match indexer::properties::read_file_properties(std::path::Path::new(&row.path)) {
            Ok(file) => (Some(file), None),
            Err(error) => (None, Some(error)),
        };
    TrackProperties {
        track_id,
        library,
        file,
        file_error,
    }
}

/// Получить свойства трека: библиотечные сведения, технические параметры файла
/// и все теговые блоки (включая пустые). Ошибка чтения файла не скрывает
/// библиотечные данные — она возвращается в `fileError`.
#[tauri::command]
pub async fn get_track_properties(
    track_id: i64,
    state: State<'_, AppState>,
) -> Result<Option<TrackProperties>, String> {
    let row = with_conn(&state, |conn| {
        db::get_track_details(conn, track_id).map_err(|e| e.to_string())
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let properties =
        tauri::async_runtime::spawn_blocking(move || load_track_properties(track_id, &row))
            .await
            .map_err(|e| format!("поток чтения свойств трека упал: {e}"))?;
    Ok(Some(properties))
}

// ---------------------------------------------------------------------------
// Плейлисты и «Избранное» (треки + альбомы)
// ---------------------------------------------------------------------------

/// Список всех плейлистов (включая заготовленный «Избранное»).
#[tauri::command]
pub fn list_playlists(state: State<'_, AppState>) -> Result<Vec<PlaylistItem>, String> {
    with_conn(&state, |conn| {
        db::list_playlists(conn).map_err(|e| e.to_string())
    })
}

/// Автоматические миксы («Микс дня», «Открытия недели», 3 микса по жанрам).
#[tauri::command]
pub fn get_mixes(state: State<'_, AppState>) -> Result<Vec<MixItem>, String> {
    with_conn(&state, |conn| {
        db::mixes::get_mixes(conn).map_err(|e| e.to_string())
    })
}

/// Переключить статус «Избранное» для трека. Возвращает новое состояние.
#[tauri::command]
pub fn toggle_favorite_track(state: State<'_, AppState>, track_id: i64) -> Result<bool, String> {
    with_conn(&state, |conn| {
        db::toggle_favorite_track(conn, track_id).map_err(|e| e.to_string())
    })
}

/// Список ID избранных альбомов (свежедобавленные сверху).
#[tauri::command]
pub fn list_favorite_albums(state: State<'_, AppState>) -> Result<Vec<i64>, String> {
    with_conn(&state, |conn| {
        db::list_favorite_albums(conn).map_err(|e| e.to_string())
    })
}

/// Переключить статус «Избранное» для альбома. Возвращает новое состояние.
#[tauri::command]
pub fn toggle_favorite_album(state: State<'_, AppState>, album_id: i64) -> Result<bool, String> {
    with_conn(&state, |conn| {
        db::toggle_favorite_album(conn, album_id).map_err(|e| e.to_string())
    })
}

/// Создать пользовательский плейлист (опционально с первым треком и описанием).
#[tauri::command]
pub fn create_playlist(
    state: State<'_, AppState>,
    name: String,
    initial_track_id: Option<i64>,
    description: Option<String>,
) -> Result<PlaylistItem, String> {
    with_conn(&state, |conn| {
        db::create_playlist_with_description(
            conn,
            &name,
            initial_track_id,
            description.as_deref().unwrap_or(""),
        )
        .map_err(|e| e.to_string())
    })
}

/// Добавить трек в плейлист (без дубликатов).
#[tauri::command]
pub fn add_track_to_playlist(
    state: State<'_, AppState>,
    playlist_id: i64,
    track_id: i64,
) -> Result<bool, String> {
    with_conn(&state, |conn| {
        db::add_track_to_playlist(conn, playlist_id, track_id).map_err(|e| e.to_string())
    })
}

/// Удалить трек из плейлиста.
#[tauri::command]
pub fn remove_track_from_playlist(
    state: State<'_, AppState>,
    playlist_id: i64,
    track_id: i64,
) -> Result<bool, String> {
    with_conn(&state, |conn| {
        db::remove_track_from_playlist(conn, playlist_id, track_id).map_err(|e| e.to_string())
    })
}

// ---------------------------------------------------------------------------
// Плейлисты: удаление, переименование, обложки (задача 8)
// ---------------------------------------------------------------------------

/// Каталог пользовательских обложек плейлистов: app_data_dir/covers/playlists.
fn playlist_covers_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("не удалось получить каталог данных: {e}"))?
        .join("covers")
        .join("playlists");
    std::fs::create_dir_all(&dir).map_err(|e| format!("каталог обложек плейлистов: {e}"))?;
    Ok(dir)
}

/// Разрешённые расширения изображения пользовательской обложки.
fn cover_image_ext(path: &std::path::Path) -> Result<&'static str, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| "у файла обложки нет расширения".to_string())?;
    match ext.as_str() {
        "jpg" | "jpeg" => Ok("jpg"),
        "png" => Ok("png"),
        "webp" => Ok("webp"),
        _ => Err(format!(
            "формат обложки «{ext}» не поддерживается (jpg, png, webp)"
        )),
    }
}

/// Удалить файлы обложек плейлистов (best effort, пропуски не прерывают операцию).
fn delete_playlist_cover_files(paths: Vec<PathBuf>) {
    for path in paths {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("не удалось удалить обложку плейлиста {}: {e}", path.display());
            }
        }
    }
}

/// Удалить пользовательский плейлист (системный «Избранное» — запрещено).
#[tauri::command]
pub fn delete_playlist(
    state: State<'_, AppState>,
    app: AppHandle,
    playlist_id: i64,
) -> Result<(), String> {
    let old_covers = with_conn(&state, |conn| {
        let old_cover =
            db::delete_playlist(conn, playlist_id).map_err(|e| e.to_string())?;
        let dir = playlist_covers_dir(&app)?;
        Ok(vec![old_cover]
            .into_iter()
            .flatten()
            .map(std::path::PathBuf::from)
            .filter(|p| p.starts_with(&dir))
            .collect::<Vec<_>>())
    })?;
    delete_playlist_cover_files(old_covers);
    Ok(())
}

/// Переименовать плейлист (системный «Избранное» — запрещено).
#[tauri::command]
pub fn rename_playlist(
    state: State<'_, AppState>,
    playlist_id: i64,
    new_name: String,
) -> Result<(), String> {
    with_conn(&state, |conn| {
        db::rename_playlist(conn, playlist_id, &new_name).map_err(|e| e.to_string())
    })
}

/// Обновить название и описание пользовательского плейлиста.
#[tauri::command]
pub fn update_playlist(
    state: State<'_, AppState>,
    playlist_id: i64,
    name: String,
    description: String,
) -> Result<PlaylistItem, String> {
    with_conn(&state, |conn| {
        db::update_playlist(conn, playlist_id, &name, &description).map_err(|e| e.to_string())
    })
}

const MAX_COVER_PREVIEW_BYTES: usize = 20 * 1024 * 1024;

/// Компактный Base64-кодировщик без внешних крейтов (для превью выбранной обложки).
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Прочитать локальный файл обложки и вернуть data-URL для предпросмотра
/// в окне создания/редактирования плейлиста до сохранения в каталог covers.
#[tauri::command]
pub fn read_cover_image_preview(image_path: String) -> Result<String, String> {
    let source = std::path::PathBuf::from(&image_path);
    if !source.is_file() {
        return Err(format!("файл обложки не найден: {image_path}"));
    }
    let ext = cover_image_ext(&source)?;
    let bytes = std::fs::read(&source).map_err(|e| format!("чтение обложки: {e}"))?;
    if bytes.is_empty() {
        return Err("файл обложки пуст".into());
    }
    if bytes.len() > MAX_COVER_PREVIEW_BYTES {
        return Err("файл обложки слишком большой (максимум 20 МБ)".into());
    }
    let mime = match ext {
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    };
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

/// Установить пользовательскую обложку плейлиста: копия изображения кладётся в
/// covers/playlists, БД хранит абсолютный путь. Возвращает новый путь.
#[tauri::command]
pub fn set_playlist_cover(
    state: State<'_, AppState>,
    app: AppHandle,
    playlist_id: i64,
    image_path: String,
) -> Result<String, String> {
    let source = std::path::PathBuf::from(&image_path);
    if !source.is_file() {
        return Err(format!("файл обложки не найден: {image_path}"));
    }
    let ext = cover_image_ext(&source)?;
    let bytes = std::fs::read(&source).map_err(|e| format!("чтение обложки: {e}"))?;
    if bytes.is_empty() {
        return Err("файл обложки пуст".into());
    }

    // Имя содержит хэш содержимого: WebView не кэширует старый файл по одному
    // и тому же URL при смене картинки.
    let covers_dir = playlist_covers_dir(&app)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&bytes, &mut hasher);
    let target = covers_dir.join(format!("pl-{playlist_id}-{:x}.{ext}", std::hash::Hasher::finish(&hasher)));
    std::fs::write(&target, &bytes).map_err(|e| format!("запись обложки: {e}"))?;

    let old_paths = with_conn(&state, |conn| {
        let old_cover = db::set_playlist_cover_path(
            conn,
            playlist_id,
            &target.to_string_lossy(),
        )
        .map_err(|e| e.to_string())?;
        let mut paths: Vec<PathBuf> = Vec::new();
        if let Some(old) = old_cover {
            let old = std::path::PathBuf::from(old);
            if old != target && old.starts_with(&covers_dir) {
                paths.push(old);
            }
        }
        Ok(paths)
    })?;
    delete_playlist_cover_files(old_paths);
    Ok(target.to_string_lossy().to_string())
}

/// Убрать пользовательскую обложку плейлиста (вернуться к коллажу из треков).
#[tauri::command]
pub fn clear_playlist_cover(
    state: State<'_, AppState>,
    app: AppHandle,
    playlist_id: i64,
) -> Result<(), String> {
    let covers_dir = playlist_covers_dir(&app)?;
    let old_paths = with_conn(&state, |conn| {
        let old_cover =
            db::clear_playlist_cover_path(conn, playlist_id).map_err(|e| e.to_string())?;
        Ok(old_cover
            .map(std::path::PathBuf::from)
            .filter(|p| p.starts_with(&covers_dir))
            .into_iter()
            .collect::<Vec<_>>())
    })?;
    delete_playlist_cover_files(old_paths);
    Ok(())
}

// ---------------------------------------------------------------------------
// Экспорт и импорт плейлистов (M3U8)
// ---------------------------------------------------------------------------

/// Итог импорта плейлиста для фронтенда.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlaylistResult {
    pub playlist: PlaylistItem,
    pub resolved: usize,
    pub skipped: usize,
}

/// Экспортировать плейлист в файл M3U8 (Extended M3U, UTF-8).
/// Путь выбирается фронтендом через системный диалог сохранения.
/// Возвращает количество записанных треков.
#[tauri::command]
pub fn export_playlist(
    state: State<'_, AppState>,
    playlist_id: i64,
    target_path: String,
) -> Result<usize, String> {
    let target = std::path::PathBuf::from(&target_path);
    if target.is_dir() {
        return Err("путь для сохранения указывает на каталог".to_string());
    }
    let tracks = with_conn(&state, |conn| {
        db::get_playlist_export_tracks(conn, playlist_id).map_err(|e| e.to_string())
    })?;
    if tracks.is_empty() {
        return Err("плейлист пуст — экспортировать нечего".to_string());
    }
    let export_tracks: Vec<crate::playlist_io::TrackExportInfo> = tracks
        .into_iter()
        .map(|t| crate::playlist_io::TrackExportInfo {
            path: t.path,
            title: t.title,
            artist_name: t.artist_name,
            duration_ms: t.duration_ms,
        })
        .collect();
    crate::playlist_io::write_m3u8_file(&target, &export_tracks)?;
    Ok(export_tracks.len())
}

/// Импортировать плейлист из файла M3U/M3U8: сопоставление треков по пути
/// файла (регистронезависимо), ненайденные записи пропускаются. Имя плейлиста
/// берётся из имени файла. Возвращает созданный плейлист и статистику.
#[tauri::command]
pub fn import_playlist(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<ImportPlaylistResult, String> {
    state.check_not_scanning()?;
    let source = std::path::PathBuf::from(&source_path);
    if !source.is_file() {
        return Err(format!("файл плейлиста не найден: {source_path}"));
    }
    let name = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .ok_or_else(|| format!("не удалось определить имя плейлиста из {source_path}"))?;

    let text = crate::playlist_io::read_m3u8_file(&source)?;
    let base_dir = source.parent().map(|p| p.to_path_buf());
    let entries = crate::playlist_io::parse_m3u8(&text, base_dir.as_deref());
    let paths: Vec<String> = entries.into_iter().map(|e| e.path).collect();

    let report = with_conn(&state, |conn| {
        db::import_playlist_from_paths(conn, &name, &paths).map_err(|e| e.to_string())
    })?;
    Ok(ImportPlaylistResult {
        playlist: report.playlist,
        resolved: report.resolved,
        skipped: report.skipped,
    })
}

// ---------------------------------------------------------------------------
// Плеер (задача 3.4)
// ---------------------------------------------------------------------------

/// Резолв треков очереди из БД: только доступные (`available = 1`);
/// несуществующие id молча отфильтровываются (решение о пустом результате —
/// на стороне команды).
fn resolve_queue_items(conn: &Connection, track_ids: &[i64]) -> Result<Vec<QueueItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT path, duration_ms, rg_track_gain_db, rg_album_gain_db
             FROM tracks WHERE id = ?1 AND available = 1",
        )
        .map_err(|e| format!("не удалось подготовить запрос трека: {e}"))?;
    let mut items = Vec::with_capacity(track_ids.len());
    for &track_id in track_ids {
        let row = stmt.query_row([track_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<f64>>(2)?,
                row.get::<_, Option<f64>>(3)?,
            ))
        });
        match row {
            Ok((path, duration_ms, rg_track_gain_db, rg_album_gain_db)) => {
                items.push(QueueItem {
                    track_id,
                    path: PathBuf::from(path),
                    duration_ms,
                    rg_track_gain_db,
                    rg_album_gain_db,
                })
            }
            // Нет строки (id не существует или файл недоступен) — пропуск.
            Err(rusqlite::Error::QueryReturnedNoRows) => continue,
            Err(e) => return Err(format!("не удалось прочитать трек #{track_id}: {e}")),
        }
    }
    Ok(items)
}

/// Резолв всех доступных треков фонотеки для перемешивания библиотеки.
fn resolve_library_queue_items(conn: &Connection) -> Result<Vec<QueueItem>, String> {
    let rows = db::list_playable_tracks(conn)
        .map_err(|e| format!("не удалось загрузить треки фонотеки: {e}"))?;
    Ok(rows
        .into_iter()
        .map(|row| QueueItem {
            track_id: row.id,
            path: PathBuf::from(row.path),
            duration_ms: row.duration_ms,
            rg_track_gain_db: row.rg_track_gain_db,
            rg_album_gain_db: row.rg_album_gain_db,
        })
        .collect())
}

/// Валидация индекса элемента относительно текущей длины очереди.
fn validate_queue_index(index: usize, queue_len: usize) -> Result<(), String> {
    if index >= queue_len {
        return Err(format!(
            "Индекс очереди {index} вне диапазона (размер очереди: {queue_len})"
        ));
    }
    Ok(())
}

/// Пересчёт стартового индекса после фильтрации недоступных треков:
/// сопоставляем выбранный id с его позицией в отфильтрованном списке.
fn remap_start_index(
    track_ids: &[i64],
    start_index: usize,
    items: &[QueueItem],
) -> usize {
    track_ids
        .get(start_index)
        .and_then(|id| items.iter().position(|item| item.track_id == *id))
        .unwrap_or(0)
}

/// Общая реализация `play_tracks`/`play_track`: резолв через БД, затем
/// команда в плеер. Порядок захвата ресурсов: БД (и освобождение) → плеер —
/// инверсии локов с `Mutex<Connection>` нет.
fn start_playback(
    app: &AppHandle,
    state: &State<'_, AppState>,
    track_ids: &[i64],
    start_index: usize,
) -> Result<(), String> {
    let items = with_conn(state, |conn| resolve_queue_items(conn, track_ids))?;
    if items.is_empty() {
        return Err("Ни один из указанных треков не найден в библиотеке".to_string());
    }
    // Недоступные id были отфильтрованы, поэтому исходный `start_index`
    // может указывать не на тот элемент. Пересчитываем индекс по id трека,
    // который пользователь выбрал; если выбранный трек недоступен — стартуем
    // с первого доступного.
    let remapped_index = remap_start_index(track_ids, start_index, &items);
    app.state::<PlayerHandle>().play(items, remapped_index);
    Ok(())
}

/// Заменить очередь и начать воспроизведение с `startIndex`.
#[tauri::command]
pub async fn play_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
    start_index: usize,
) -> Result<(), String> {
    start_playback(&app, &state, &track_ids, start_index)
}

/// Играть один трек (очередь из одного элемента).
#[tauri::command]
pub async fn play_track(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: i64,
) -> Result<(), String> {
    start_playback(&app, &state, &[track_id], 0)
}

/// Добавить треки в конец текущей очереди без прерывания воспроизведения.
#[tauri::command]
pub async fn enqueue(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
) -> Result<(), String> {
    let items = with_conn(&state, |conn| resolve_queue_items(conn, &track_ids))?;
    if items.is_empty() {
        return Err("Ни один из указанных треков не найден в библиотеке".to_string());
    }
    app.state::<PlayerHandle>().enqueue(items);
    Ok(())
}

/// Пауза.
#[tauri::command]
pub async fn pause(player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.pause();
    Ok(())
}

/// Продолжить воспроизведение.
#[tauri::command]
pub async fn resume(player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.resume();
    Ok(())
}

/// Остановить (очередь сохраняется).
#[tauri::command]
pub async fn stop(player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.stop();
    Ok(())
}

/// Ручной переход к следующему треку.
#[tauri::command]
pub async fn next_track(_app: AppHandle, player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.next_track();
    Ok(())
}

/// Ручной переход к предыдущему треку (позиция > 3000 мс — рестарт текущего).
#[tauri::command]
pub async fn previous_track(_app: AppHandle, player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.prev_track();
    Ok(())
}

/// Перемотка активного трека, мс (клампится к [0, duration] в плеере).
#[tauri::command]
pub async fn seek(player: State<'_, PlayerHandle>, position_ms: i64) -> Result<(), String> {
    player.seek(position_ms);
    Ok(())
}

/// Громкость, 0.0..=1.0; вне диапазона — ошибка (клампинг делает плеер,
/// но контракт команды требует валидный вход).
#[tauri::command]
pub async fn set_volume(player: State<'_, PlayerHandle>, volume: f64) -> Result<(), String> {
    if !(0.0..=1.0).contains(&volume) {
        return Err(format!("Громкость должна быть в диапазоне 0.0..=1.0, получено: {volume}"));
    }
    player.set_volume(volume as f32);
    Ok(())
}

/// Случайный порядок вкл/выкл.
#[tauri::command]
pub async fn set_shuffle(player: State<'_, PlayerHandle>, shuffle: bool) -> Result<(), String> {
    player.set_shuffle(shuffle);
    Ok(())
}

/// Режим повтора: "off" | "all" | "one".
#[tauri::command]
pub async fn set_repeat(player: State<'_, PlayerHandle>, mode: RepeatMode) -> Result<(), String> {
    player.set_repeat(mode);
    Ok(())
}

/// Снимок состояния плеера (чтение под lock, запросов в аудио-поток нет).
#[tauri::command]
pub async fn player_state(player: State<'_, PlayerHandle>) -> Result<PlayerSnapshot, String> {
    Ok(player.snapshot())
}

// ---------------------------------------------------------------------------
// Управление очередью воспроизведения и перемешка библиотеки
// ---------------------------------------------------------------------------

/// Снимок текущей очереди воспроизведения (порядок trackIds с учётом shuffle).
#[tauri::command]
pub async fn get_queue(player: State<'_, PlayerHandle>) -> Result<QueueSnapshot, String> {
    Ok(player.queue_snapshot())
}

/// Перемешать указанный список треков (альбом, артист, микс) и начать
/// воспроизведение со случайного первого трека.
#[tauri::command]
pub async fn play_tracks_shuffled(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
) -> Result<(), String> {
    let items = with_conn(&state, |conn| resolve_queue_items(conn, &track_ids))?;
    if items.is_empty() {
        return Err("Ни один из указанных треков не найден в библиотеке".to_string());
    }
    app.state::<PlayerHandle>().play_shuffled(items);
    Ok(())
}

/// Перемешать всю доступную фонотеку и начать воспроизведение с первого
/// перемешанного трека. Загружает все `available = 1` треки напрямую из SQLite.
#[tauri::command]
pub async fn play_library_shuffled(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let items = with_conn(&state, resolve_library_queue_items)?;
    if items.is_empty() {
        return Err("В фонотеке нет доступных треков для воспроизведения".to_string());
    }
    app.state::<PlayerHandle>().play_shuffled(items);
    Ok(())
}

/// Вставить треки сразу после активного трека («Воспроизвести следующим»).
#[tauri::command]
pub async fn enqueue_next(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
) -> Result<(), String> {
    let items = with_conn(&state, |conn| resolve_queue_items(conn, &track_ids))?;
    if items.is_empty() {
        return Err("Ни один из указанных треков не найден в библиотеке".to_string());
    }
    app.state::<PlayerHandle>().enqueue_next(items);
    Ok(())
}

/// Переключиться на трек по индексу в текущем порядке очереди.
#[tauri::command]
pub async fn play_queue_index(
    player: State<'_, PlayerHandle>,
    index: usize,
) -> Result<(), String> {
    let queue_len = player.queue_snapshot().track_ids.len();
    validate_queue_index(index, queue_len)?;
    player.play_at(index);
    Ok(())
}

/// Удалить трек из очереди по индексу в текущем порядке.
#[tauri::command]
pub async fn remove_from_queue(
    player: State<'_, PlayerHandle>,
    index: usize,
) -> Result<(), String> {
    let queue_len = player.queue_snapshot().track_ids.len();
    validate_queue_index(index, queue_len)?;
    player.remove_at(index);
    Ok(())
}

/// Переместить трек в очереди с позиции `fromIndex` на `toIndex`.
#[tauri::command]
pub async fn move_queue_item(
    player: State<'_, PlayerHandle>,
    from_index: usize,
    to_index: usize,
) -> Result<(), String> {
    let queue_len = player.queue_snapshot().track_ids.len();
    validate_queue_index(from_index, queue_len)?;
    validate_queue_index(to_index, queue_len)?;
    player.move_item(from_index, to_index);
    Ok(())
}

/// Полностью очистить очередь воспроизведения и остановить плеер.
#[tauri::command]
pub async fn clear_queue(player: State<'_, PlayerHandle>) -> Result<(), String> {
    player.clear_queue();
    Ok(())
}

// ---------------------------------------------------------------------------
// DSP и 10-полосный эквалайзер
// ---------------------------------------------------------------------------

/// Ключ хранения состояния DSP в таблице `settings`.
pub const DSP_STATE_SETTING_KEY: &str = "dsp_state";

/// Загружает сохранённое состояние DSP из БД (при отсутствии или повреждённом JSON — дефолт).
pub fn load_persisted_dsp_state(conn: &Connection) -> DspState {
    db::get_setting(conn, DSP_STATE_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<DspState>(&raw).ok())
        .map(DspState::normalized)
        .unwrap_or_default()
}

/// Сохраняет состояние DSP в таблицу `settings` в формате JSON.
fn persist_dsp_state(conn: &Connection, state: &DspState) -> Result<(), String> {
    let json = serde_json::to_string(state)
        .map_err(|e| format!("не удалось сериализовать состояние DSP: {e}"))?;
    db::set_setting(conn, DSP_STATE_SETTING_KEY, &json)
        .map_err(|e| format!("не удалось сохранить состояние DSP: {e}"))
}

/// Получить текущее состояние DSP (Bypass, Preamp, Crossfade, 10 полос EQ).
#[tauri::command]
pub async fn get_dsp_state(player: State<'_, PlayerHandle>) -> Result<DspState, String> {
    Ok(player.dsp_state())
}

/// Обновить состояние DSP в реальном времени и сохранить его в локальной БД.
#[tauri::command]
pub async fn set_dsp_state(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    state: DspState,
) -> Result<DspState, String> {
    let applied = player.set_dsp_state(state);
    with_conn(&app_state, |conn| persist_dsp_state(conn, &applied))?;
    Ok(applied)
}

/// Включает/выключает спектроанализатор (событие `spectrum` эмитится только
/// пока флаг поднят — фронт подписывается на время видимости канваса EQ).
#[tauri::command]
pub async fn set_spectrum_enabled(
    player: State<'_, PlayerHandle>,
    enabled: bool,
) -> Result<(), String> {
    player.set_spectrum_enabled(enabled);
    Ok(())
}

// ---------------------------------------------------------------------------
// Спектроанализатор: выделенный поток-эмиттер события `spectrum`.
// ---------------------------------------------------------------------------

/// Период эмиссии спектра (≈30 Гц — плавная анимация канваса).
const SPECTRUM_TICK: Duration = Duration::from_millis(33);

/// Цикл spectrum-потока: читает готовые бины из анализатора плеера и эмитит
/// событие `spectrum`, пока флаг включён. Никаких emit из аудио-потоков —
/// только здесь (зеркало обязательства emitter-потока 3.3/3.4).
fn spectrum_loop(app: AppHandle, player: PlayerHandle, stop: Arc<AtomicBool>) {
    loop {
        thread::sleep(SPECTRUM_TICK);
        if stop.load(Ordering::Acquire) {
            break;
        }
        if !player.spectrum_enabled() {
            continue;
        }
        let bins = player.spectrum_bins();
        if bins.is_empty() {
            continue;
        }
        let _ = app.emit("spectrum", serde_json::json!({ "bins": bins }));
    }
}

/// Добавляет spectrum-поток к плееру (вызывается из `setup`). Стоп-флаг
/// возвращается наружу — гасится вместе с emitter-потоком при выходе.
pub fn spawn_spectrum_loop(
    app: AppHandle,
    player: &PlayerHandle,
) -> Result<(Arc<AtomicBool>, thread::JoinHandle<()>), String> {
    let stop = Arc::new(AtomicBool::new(false));
    let thread = thread::Builder::new()
        .name("mmplayer-spectrum".to_owned())
        .spawn({
            let app = app.clone();
            let player = player.clone();
            let stop = Arc::clone(&stop);
            move || spectrum_loop(app, player, stop)
        })
        .map_err(|err| format!("не удалось запустить поток спектра: {err}"))?;
    Ok((stop, thread))
}

// ---------------------------------------------------------------------------
// VST-плагины (шаг 5): тонкие команды над VstEngine + персист в settings.
// ---------------------------------------------------------------------------

/// Загружает сохранённую цепочку VST из БД (при отсутствии/повреждённом JSON — пустая).
pub fn load_persisted_vst_chain(conn: &Connection) -> VstChainState {
    db::get_setting(conn, VST_CHAIN_SETTINGS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<VstChainState>(&raw).ok())
        .map(|s| s.normalized())
        .unwrap_or_default()
}

/// Сохраняет цепочку VST в таблицу `settings` в формате JSON.
fn persist_vst_chain(conn: &Connection, chain: &VstChainState) -> Result<(), String> {
    let json = serde_json::to_string(chain)
        .map_err(|e| format!("не удалось сериализовать цепочку VST: {e}"))?;
    db::set_setting(conn, VST_CHAIN_SETTINGS_KEY, &json)
        .map_err(|e| format!("не удалось сохранить цепочку VST: {e}"))
}

/// Снимок описаний плагинов активной цепочки.
fn engine_chain(player: &PlayerHandle) -> VstChainState {
    VstChainState {
        plugins: player.vst_engine().specs(),
    }
}

/// Список VST-плагинов текущей цепочки (порядок = порядок обработки).
#[tauri::command]
pub async fn list_vst_plugins(player: State<'_, PlayerHandle>) -> Result<Vec<VstPluginSpec>, String> {
    Ok(player.vst_engine().specs())
}

/// Добавить VST-плагин (.dll) в конец цепочки. Файл должен существовать;
/// имя берётся из плагина, при неудаче — из имени файла.
#[tauri::command]
pub async fn add_vst_plugin(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    path: String,
) -> Result<VstPluginSpec, String> {
    let file = PathBuf::from(&path);
    if !file.is_file() {
        return Err(format!("Файл не найден: {path}"));
    }
    if file.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() != Some("dll") {
        return Err("Поддерживаются только плагины VST2 (.dll)".to_string());
    }

    let mut engine = player.vst_engine();
    let name = engine
        .probe_name(&path)
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            file.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("VST плагин")
                .to_string()
        });

    let mut chain = VstChainState {
        plugins: engine.specs(),
    };
    let spec = VstPluginSpec::from_path_with_name(&path, name);
    chain.plugins.push(spec.clone());
    engine.sync_chain(&chain)?;
    drop(engine);

    with_conn(&app_state, |conn| persist_vst_chain(conn, &chain.normalized()))?;
    Ok(spec)
}

/// Удалить плагин из цепочки по id.
#[tauri::command]
pub async fn remove_vst_plugin(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    id: u64,
) -> Result<(), String> {
    let mut chain = engine_chain(&player);
    let before = chain.plugins.len();
    chain.plugins.retain(|p| p.id != id);
    if chain.plugins.len() == before {
        return Err("Плагин с таким id не найден".to_string());
    }
    player.vst_engine().sync_chain(&chain)?;
    with_conn(&app_state, |conn| persist_vst_chain(conn, &chain))?;
    Ok(())
}

/// Включить/выключить плагин (включение лениво загружает DLL).
#[tauri::command]
pub async fn set_vst_plugin_enabled(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    id: u64,
    enabled: bool,
) -> Result<(), String> {
    let mut chain = engine_chain(&player);
    let spec = chain
        .get_mut(id)
        .ok_or_else(|| "Плагин с таким id не найден".to_string())?;
    if spec.enabled == enabled {
        return Ok(());
    }
    spec.enabled = enabled;
    player.vst_engine().sync_chain(&chain)?;
    with_conn(&app_state, |conn| persist_vst_chain(conn, &chain))?;
    Ok(())
}

/// Переставить плагины: новый порядок задаётся списком id (полным).
#[tauri::command]
pub async fn reorder_vst_plugins(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<(), String> {
    let mut chain = engine_chain(&player);
    if ids.len() != chain.plugins.len() {
        return Err("Порядок должен содержать все плагины цепочки".to_string());
    }
    let mut ordered = Vec::with_capacity(chain.plugins.len());
    for id in ids {
        let Some(pos) = chain.plugins.iter().position(|p| p.id == id) else {
            return Err("Плагин с таким id не найден".to_string());
        };
        ordered.push(chain.plugins.remove(pos));
    }
    chain.plugins = ordered;
    player.vst_engine().sync_chain(&chain)?;
    with_conn(&app_state, |conn| persist_vst_chain(conn, &chain))?;
    Ok(())
}

/// Установить значение параметра плагина (нормализованное 0..1).
#[tauri::command]
pub async fn set_vst_plugin_params(
    player: State<'_, PlayerHandle>,
    app_state: State<'_, AppState>,
    id: u64,
    index: i32,
    value: f32,
) -> Result<(), String> {
    if !(0.0..=1.0).contains(&value) {
        return Err("Значение параметра должно быть в диапазоне 0..1".to_string());
    }
    let mut chain = engine_chain(&player);
    let spec = chain
        .get_mut(id)
        .ok_or_else(|| "Плагин с таким id не найден".to_string())?;
    let slot = index.max(0) as usize;
    if slot >= spec.params.len() {
        spec.params.resize(slot + 1, 0.0);
    }
    spec.params[slot] = value;
    player.vst_engine().sync_chain(&chain)?;
    with_conn(&app_state, |conn| persist_vst_chain(conn, &chain))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Фоновые потоки событий воспроизведения (задача 3.4)
// ---------------------------------------------------------------------------

/// Кандидат события прослушивания: из emitter-потока в поток-писатель БД.
/// Пороговое решение (completed / partial / пропустить) принимает поток-писатель
/// — «сторона вызова» [`db::record_play_event`].
#[derive(Debug, Clone, Copy)]
pub struct PlayCandidate {
    pub track_id: i64,
    pub played_ms: i64,
    /// `true` — естественный EOS декодера.
    pub completed: bool,
}

/// Пороговое решение о записи события прослушивания (спека фазы 3, пороги
/// зафиксированы): `Some(true)` — completed, `Some(false)` — partial,
/// `None` — без события (защита «7 главных альбомов» от скипов).
fn play_event_decision(played_ms: i64, duration_ms: i64, reached_eos: bool) -> Option<bool> {
    // Естественный конец трека — всегда completed; для переключений сверяемся
    // с порогом 90% длительности (целочисленно: 10·played >= 9·duration).
    let completed = reached_eos || (duration_ms > 0 && played_ms * 10 >= duration_ms * 9);
    if completed {
        return Some(true);
    }
    if played_ms >= PARTIAL_SWITCH_MIN_MS {
        return Some(false);
    }
    None
}

/// Текущее время, мс от эпохи Unix (0 — если часы системно некорректны).
fn unix_ms_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(0))
        .unwrap_or(0)
}

/// Пишет событие прослушивания в БД: решение по порогам + [`db::record_play_event`].
fn record_listened(conn: &mut Connection, candidate: &PlayCandidate) -> Result<(), String> {
    let duration_ms: i64 = conn
        .query_row(
            "SELECT duration_ms FROM tracks WHERE id = ?1",
            [candidate.track_id],
            |row| row.get(0),
        )
        .map_err(|e| format!("трек #{}: длительность недоступна, событие не записано: {e}", candidate.track_id))?;
    let Some(completed) = play_event_decision(candidate.played_ms, duration_ms, candidate.completed)
    else {
        // Ниже порога — БЕЗ события.
        return Ok(());
    };
    let event = PlayEvent {
        track_id: candidate.track_id,
        played_at: unix_ms_now(),
        played_ms: candidate.played_ms,
        completed,
    };
    db::record_play_event(conn, event).map_err(|e| format!("не удалось записать событие прослушивания: {e}"))
}

/// Проверяет, соответствует ли активный трек в [`PlayerSnapshot`] текущей
/// позиции в [`QueueSnapshot`]. При переключении трека `queue_snap` обновляется
/// до завершения `Decoder::open` нового файла, поэтому в этот промежуток
/// `snapshot.track_id` всё ещё указывает на прошлый трек.
fn snapshot_matches_queue(
    snapshot: &PlayerSnapshot,
    queue_snapshot: &QueueSnapshot,
) -> bool {
    match queue_snapshot
        .current_index
        .and_then(|idx| queue_snapshot.track_ids.get(idx).copied())
    {
        Some(expected_track_id) => snapshot.track_id == Some(expected_track_id),
        None => true,
    }
}

/// Цикл emitter-потока: ЕДИНСТВЕННЫЙ потребитель [`PlayerHandle::take_event`]
/// (обязательство ревью 3.3). События плеера → Tauri-события (kebab-case,
/// camelCase-ключи) и, для `track-ended`, — в очередь поток-писателя БД.
/// Раз в 100 мс читает снимок плеера: прогресс (`playback-progress`, только
/// в Playing), смену трека (`track-started`) и состояния (`player-state`).
/// Никаких emit из аудио/cpal-потоков — только здесь.
fn emitter_loop(
    app: AppHandle,
    player: PlayerHandle,
    candidates: mpsc::Sender<PlayCandidate>,
    stop: Arc<AtomicBool>,
) {
    let initial = player.snapshot();
    let mut last_track_id = initial.track_id;
    let mut last_state = initial.state;
    let mut last_queue_revision = player.queue_snapshot().revision;

    while !stop.load(Ordering::Acquire) {
        // Дренаж событий плеера (неблокирующий, канал один на всех).
        while let Some(event) = player.take_event() {
            match event {
                PlayerEvent::TrackEnded { track_id, played_ms, completed, .. } => {
                    let _ = app.emit(
                        "track-ended",
                        serde_json::json!({
                            "trackId": track_id,
                            "playedMs": played_ms,
                            "completed": completed,
                        }),
                    );
                    let _ = candidates.send(PlayCandidate { track_id, played_ms, completed });
                }
                PlayerEvent::TrackError { track_id, message, .. } => {
                    let _ = app.emit(
                        "track-error",
                        serde_json::json!({ "trackId": track_id, "message": message }),
                    );
                }
            }
        }

        // Переходы и прогресс — из снимка (его обновляет внутренний тикер плеера).
        // Сначала отправляем `queue-changed`, чтобы фронтенд знал актуальную очередь
        // до прихода `track-started`. Пока декодер открывает новый трек (очередь уже
        // сдвинулась, а `snapshot.track_id` ещё указывает на прошлый), пропускаем
        // устаревшие `track-started` и `playback-progress`, чтобы UI не дёргался назад.
        let snapshot = player.snapshot();
        let queue_snapshot = player.queue_snapshot();
        if queue_snapshot.revision != last_queue_revision {
            last_queue_revision = queue_snapshot.revision;
            let _ = app.emit("queue-changed", &queue_snapshot);
        }
        let synced = snapshot_matches_queue(&snapshot, &queue_snapshot);
        if snapshot.track_id.is_none() {
            last_track_id = None;
        } else if synced && snapshot.track_id != last_track_id {
            last_track_id = snapshot.track_id;
            if let Some(track_id) = snapshot.track_id {
                let _ = app.emit(
                    "track-started",
                    serde_json::json!({
                        "trackId": track_id,
                        "positionMs": snapshot.position_ms,
                        "durationMs": snapshot.duration_ms,
                    }),
                );
            }
        }
        if snapshot.state != last_state {
            last_state = snapshot.state;
            let _ = app.emit("player-state", serde_json::json!({ "state": snapshot.state }));
        }
        if synced && snapshot.state == PlaybackState::Playing {
            let _ = app.emit(
                "playback-progress",
                serde_json::json!({
                    "trackId": snapshot.track_id,
                    "positionMs": snapshot.position_ms,
                    "durationMs": snapshot.duration_ms,
                }),
            );
        }

        thread::sleep(EMITTER_TICK);
    }
}

/// Цикл потока-писателя play_events: СОБСТВЕННОЕ соединение БД (`db::open_at`,
/// WAL + busy_timeout из open_at) — запись не из аудио/cpal-потоков и не под
/// общим `Mutex<AppState>`. Блокируется на `recv`; выход — по disconnect
/// канала (flush при завершении приложения дрейнует всё накопленное).
fn playback_writer_loop(db_path: PathBuf, receiver: mpsc::Receiver<PlayCandidate>) {
    let mut connection = match db::open_at(&db_path) {
        Ok(connection) => connection,
        Err(err) => {
            eprintln!("EventWriter: БД недоступна, прослушивания не записываются: {err}");
            return;
        }
    };
    while let Ok(candidate) = receiver.recv() {
        if let Err(err) = record_listened(&mut connection, &candidate) {
            eprintln!("EventWriter: {err}");
        }
    }
}

/// Хэндл фоновых потоков событий воспроизведения. Живёт в managed state;
/// [`PlaybackEventLoop::flush`] вызывается из `RunEvent::Exit`.
pub struct PlaybackEventLoop {
    emitter_stop: Arc<AtomicBool>,
    emitter_thread: Mutex<Option<thread::JoinHandle<()>>>,
    candidate_sender: Mutex<Option<mpsc::Sender<PlayCandidate>>>,
    writer_thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl PlaybackEventLoop {
    /// Останавливает emitter, разрывает канал кандидатов и дожидается
    /// писателя (дрен накопленных событий). Бюджеты ограничены — exit-путь
    /// блокируется не дольше ~2 с. Повторный вызов безопасен.
    pub fn flush(&self) {
        self.emitter_stop.store(true, Ordering::Release);
        join_bounded(&self.emitter_thread, EMITTER_EXIT_BUDGET);
        // После выхода emitter'а его клон отправителя уничтожен: dropping
        // последнего отправителя даёт писателю disconnect после дренажа.
        if let Some(sender) = self
            .candidate_sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            drop(sender);
        }
        join_bounded(&self.writer_thread, WRITER_FLUSH_BUDGET);
    }
}

/// Ограниченное по времени ожидание завершения потока: `std` join без
/// таймаута, поэтому сначала поллим `is_finished` в рамках бюджета, затем
/// join только завершившегося потока. Не дождались — поток завершится вместе
/// с процессом (emitter увидит stop-флаг, писатель — disconnect канала).
fn join_bounded(slot: &Mutex<Option<thread::JoinHandle<()>>>, budget: Duration) {
    let handle = slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let Some(handle) = handle else {
        return;
    };
    let deadline = Instant::now() + budget;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

/// Запускает emitter-поток и поток-писатель play_events. Вызывается из
/// `setup`; хэндл управляется через `app.manage(PlaybackEventLoop)`.
pub fn spawn_playback_event_loop(
    app: AppHandle,
    player: PlayerHandle,
    db_path: PathBuf,
) -> Result<PlaybackEventLoop, String> {
    let (candidate_sender, candidate_receiver) = mpsc::channel::<PlayCandidate>();
    let emitter_stop = Arc::new(AtomicBool::new(false));

    let emitter_thread = thread::Builder::new()
        .name("mmplayer-playback-emitter".to_owned())
        .spawn({
            let app = app.clone();
            let stop = Arc::clone(&emitter_stop);
            let candidate_sender = candidate_sender.clone();
            move || emitter_loop(app, player, candidate_sender, stop)
        })
        .map_err(|err| format!("не удалось запустить поток событий плеера: {err}"))?;

    let writer_thread = thread::Builder::new()
        .name("mmplayer-playback-writer".to_owned())
        .spawn(move || playback_writer_loop(db_path, candidate_receiver))
        .map_err(|err| format!("не удалось запустить поток записи прослушиваний: {err}"))?;

    Ok(PlaybackEventLoop {
        emitter_stop,
        emitter_thread: Mutex::new(Some(emitter_thread)),
        candidate_sender: Mutex::new(Some(candidate_sender)),
        writer_thread: Mutex::new(Some(writer_thread)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::EqMode;
    use crate::dsp::ReplayGainMode;

    fn mem_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory соединение должно открываться");
        db::init(&conn).expect("схема должна применяться");
        conn
    }

    fn insert_playable_track(conn: &Connection, duration_ms: i64) -> i64 {
        conn.execute(
            "INSERT INTO tracks (path, title, format, duration_ms, added_at, artist_name, album_title)
             VALUES (?1, 'Трек', 'flac', ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), '', '')",
            rusqlite::params![format!("C:/music/track_{duration_ms}.flac"), duration_ms],
        )
        .expect("трек должен вставляться");
        conn.last_insert_rowid()
    }

    #[test]
    fn remap_start_index_follows_selected_track_after_filtering() {
        let items = vec![
            QueueItem {
                track_id: 21,
                path: PathBuf::from("a"),
                duration_ms: 1,
                rg_track_gain_db: None,
                rg_album_gain_db: None,
            },
            QueueItem {
                track_id: 22,
                path: PathBuf::from("b"),
                duration_ms: 1,
                rg_track_gain_db: None,
                rg_album_gain_db: None,
            },
        ];
        // id 10 отфильтрован, стартовый индекс должен сместиться к id 22.
        assert_eq!(remap_start_index(&[10, 22], 1, &items), 1);
        // Выбранный id найден в списке.
        assert_eq!(remap_start_index(&[21, 22], 0, &items), 0);
        // Выбранный id недоступен — стартуем с первого доступного.
        assert_eq!(remap_start_index(&[10, 21], 0, &items), 0);
        // Индекс вне диапазона — стартуем с первого доступного.
        assert_eq!(remap_start_index(&[21], 7, &items), 0);
    }

    #[test]
    fn normalize_artist_split_exceptions_trims_dedups_keeps_order() {
        let normalized = normalize_artist_split_exceptions(vec![
            "  Gentil, Feroz & Malo  ".to_string(),
            "Gentil, Feroz & Malo".to_string(),
            "   ".to_string(),
            "Tyler, The Creator".to_string(),
            "tyler, the creator".to_string(),
        ]);
        assert_eq!(
            normalized,
            vec!["Gentil, Feroz & Malo".to_string(), "Tyler, The Creator".to_string()]
        );
        assert!(normalize_artist_split_exceptions(Vec::new()).is_empty());
    }

    #[test]
    fn play_event_decision_thresholds() {
        // Естественный EOS — completed независимо от порогов и длительности.
        assert_eq!(play_event_decision(199_000, 200_000, true), Some(true));
        assert_eq!(play_event_decision(5_000, 0, true), Some(true));
        // Ровно 90% длительности — completed (включительно).
        assert_eq!(play_event_decision(180_000, 200_000, false), Some(true));
        // Чуть меньше 90% — partial (если отыграно >= 30 с).
        assert_eq!(play_event_decision(179_999, 200_000, false), Some(false));
        // partial: >= 30 с, но < 90%.
        assert_eq!(play_event_decision(30_000, 200_000, false), Some(false));
        // Ниже порога 30 с — БЕЗ события.
        assert_eq!(play_event_decision(29_999, 200_000, false), None);
        // Длительность неизвестна (0) и EOS не достигнут — решает порог 30 с.
        assert_eq!(play_event_decision(10_000, 0, false), None);
        assert_eq!(play_event_decision(45_000, 0, false), Some(false));
    }

    #[test]
    fn record_listened_writes_completed_partial_and_skips_below_threshold() {
        let mut conn = mem_conn();
        let track = insert_playable_track(&conn, 200_000);

        // Partial-переключение (40 с из 200 с) — записано, completed = 0.
        record_listened(&mut conn, &PlayCandidate { track_id: track, played_ms: 40_000, completed: false })
            .expect("partial-событие должно записываться");
        // Ниже порога (29.999 с) — БЕЗ события.
        record_listened(&mut conn, &PlayCandidate { track_id: track, played_ms: 29_999, completed: false })
            .expect("ниже порога — тихий пропуск, не ошибка");
        // Естественный EOS — записан, completed = 1.
        record_listened(&mut conn, &PlayCandidate { track_id: track, played_ms: 200_000, completed: true })
            .expect("completed-событие должно записываться");

        let (play_count, total_played_ms): (i64, i64) = conn
            .query_row(
                "SELECT play_count, total_played_ms FROM tracks WHERE id = ?1",
                [track],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(play_count, 2, "ниже порога — события нет");
        assert_eq!(total_played_ms, 240_000);

        let (events, completed_rows): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(completed), 0) FROM play_events WHERE track_id = ?1",
                [track],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(events, 2);
        assert_eq!(completed_rows, 1, "только EOS даёт completed = 1");
    }
    #[test]
    fn load_track_lyrics_falls_back_to_db_cache_when_source_missing() {
        let conn = mem_conn();
        let dir = std::env::temp_dir()
            .join("mmplayer-cmd-lyrics")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("track.mp3");

        let frame_len = 417usize;
        let frame_count = 10usize;
        let mut data = vec![0u8; frame_len * frame_count];
        for i in 0..frame_count {
            let off = i * frame_len;
            data[off] = 0xFF;
            data[off + 1] = 0xFB;
            data[off + 2] = 0x90;
            data[off + 3] = 0x00;
        }
        std::fs::write(&audio, &data).unwrap();

        conn.execute(
            "INSERT INTO tracks (path, title, format, duration_ms, added_at, artist_name, album_title)
             VALUES (?1, 'Трек', 'mp3', 1000, '2024-01-01T00:00:00.000Z', '', '')",
            rusqlite::params![audio.to_string_lossy().to_string()],
        ).unwrap();
        let track_id = conn.last_insert_rowid();

        db::upsert_lyrics(&conn, track_id, "plain", false, "cached line 1\ncached line 2", 0).unwrap();

        std::fs::remove_file(&audio).unwrap();

        let payload = load_track_lyrics(&conn, track_id, &audio).unwrap().unwrap();
        assert_eq!(payload.track_id, track_id);
        assert_eq!(payload.source, "plain");
        assert!(!payload.is_synced);
        assert_eq!(payload.lines.len(), 2);
        assert_eq!(payload.lines[0].text, "cached line 1");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_library_queue_items_skips_unavailable_tracks() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, 180_000);
        let t2 = insert_playable_track(&conn, 240_000);
        conn.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [t2]).unwrap();

        let items = resolve_library_queue_items(&conn).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].track_id, t1);
        assert_eq!(items[0].duration_ms, 180_000);
    }

    #[test]
    fn validate_queue_index_checks_bounds() {
        assert!(validate_queue_index(0, 3).is_ok());
        assert!(validate_queue_index(2, 3).is_ok());
        assert!(validate_queue_index(3, 3).is_err());
        assert!(validate_queue_index(0, 0).is_err());
    }

    #[test]
    fn load_track_audio_info_reads_mp3_and_falls_back_to_db_when_missing() {
        let dir = std::env::temp_dir()
            .join("mmplayer-cmd-audio-info")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("sample.mp3");

        // 10 MPEG1 Layer III 128 kbps 44100 Hz stereo frames (417 bytes each)
        let frame_len = 417usize;
        let frame_count = 10usize;
        let mut data = vec![0u8; frame_len * frame_count];
        for i in 0..frame_count {
            let off = i * frame_len;
            data[off] = 0xFF;
            data[off + 1] = 0xFB;
            data[off + 2] = 0x90;
            data[off + 3] = 0x00;
        }
        std::fs::write(&audio, &data).unwrap();

        let row = db::TrackAudioRow {
            path: audio.to_string_lossy().to_string(),
            format: "mp3".into(),
            sample_rate: Some(44_100),
            bit_depth: None,
            channels: Some(2),
            duration_ms: 261,
            file_size: Some(data.len() as i64),
        };

        let live = load_track_audio_info(7, &row);
        assert_eq!(live.track_id, 7);
        assert_eq!(live.codec, "MP3");
        assert_eq!(live.sample_rate, Some(44_100));
        assert_eq!(live.channels, Some(2));
        assert!(live.bitrate_kbps.is_some());

        // Missing file: falls back to DB properties and file_size/duration_ms estimate.
        std::fs::remove_file(&audio).unwrap();
        let missing_row = db::TrackAudioRow {
            path: audio.to_string_lossy().to_string(),
            format: "flac".into(),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 100_000,
            file_size: Some(10_000_000),
        };
        let fallback = load_track_audio_info(8, &missing_row);
        assert_eq!(fallback.codec, "FLAC");
        assert_eq!(fallback.bit_depth, Some(16));
        assert_eq!(fallback.sample_rate, Some(44_100));
        assert_eq!(fallback.channels, Some(2));
        assert_eq!(fallback.bitrate_kbps, Some(800));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dsp_state_persistence_roundtrip_and_corrupt_fallback() {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        // По умолчанию возвращается дефолт (Bypass = true, 10 нулей).
        assert_eq!(load_persisted_dsp_state(&conn), DspState::default());

        let custom = DspState {
            bypass: false,
            crossfade_sec: 3.5,
            preamp_db: -2.0,
            bands: vec![4.0, 2.5, 0.0, -1.5, 0.0, 1.0, 2.0, 3.0, 1.5, 0.5],
            eq_mode: EqMode::Graphic,
            replay_gain_mode: ReplayGainMode::Off,
            parametric_bands: vec![],
        };
        persist_dsp_state(&conn, &custom).unwrap();
        assert_eq!(load_persisted_dsp_state(&conn), custom);

        // Повреждённый JSON безопасно откатывается к дефолту.
        db::set_setting(&conn, DSP_STATE_SETTING_KEY, "{broken json").unwrap();
        assert_eq!(load_persisted_dsp_state(&conn), DspState::default());
    }

    #[test]
    fn vst_chain_persistence_roundtrip_and_corrupt_fallback() {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        assert_eq!(load_persisted_vst_chain(&conn), VstChainState::default());

        let custom = VstChainState {
            plugins: vec![VstPluginSpec {
                id: 42,
                path: "C:\\VST\\mock.dll".into(),
                name: "Mock".into(),
                enabled: true,
                params: vec![0.25, 0.75],
            }],
        };
        persist_vst_chain(&conn, &custom).unwrap();
        assert_eq!(load_persisted_vst_chain(&conn), custom);

        db::set_setting(&conn, VST_CHAIN_SETTINGS_KEY, "{broken").unwrap();
        assert_eq!(load_persisted_vst_chain(&conn), VstChainState::default());
    }

    fn sample_details_row(path: &str) -> db::TrackDetailsRow {
        db::TrackDetailsRow {
            path: path.into(),
            title: "Трек".into(),
            artist_name: "Основной".into(),
            artists: vec!["Основной".into(), "Гость".into()],
            album_title: "Альбом".into(),
            album_artist_name: "Артист альбома".into(),
            year: Some(2024),
            disc_number: Some(1),
            track_number: Some(3),
            format: "flac".into(),
            sample_rate: Some(48_000),
            bit_depth: Some(24),
            channels: Some(2),
            duration_ms: 180_000,
            file_size: Some(12_345),
            mtime_ms: Some(1_700_000_000_000),
            added_at: "2024-01-01T00:00:00.000Z".into(),
            play_count: 4,
            total_played_ms: 600_000,
            last_played_at: Some("2024-02-01T00:00:00.000Z".into()),
            rating: 5,
            available: true,
            genres: vec!["Jazz".into()],
            rg_track_gain_db: None,
            rg_album_gain_db: None,
            rg_track_peak: None,
            rg_album_peak: None,
            lyrics_source: Some("lrc".into()),
            lyrics_synced: true,
            lyrics_offset_ms: 120,
        }
    }

    #[test]
    fn track_properties_library_info_maps_details_row() {
        let row = sample_details_row("C:/music/a.flac");
        let info = library_info(&row);

        assert_eq!(info.path, "C:/music/a.flac");
        assert_eq!(info.title, "Трек");
        assert_eq!(info.artists, vec!["Основной", "Гость"]);
        assert_eq!(info.album_artist_name, "Артист альбома");
        assert_eq!(info.format, "FLAC");
        assert_eq!(info.sample_rate, Some(48_000));
        assert_eq!(info.bit_depth, Some(24));
        assert_eq!(info.channels, Some(2));
        assert_eq!(info.genres, vec!["Jazz"]);
        assert_eq!(info.lyrics_source.as_deref(), Some("lrc"));
        assert!(info.lyrics_synced);
        assert_eq!(info.lyrics_offset_ms, 120);
        assert_eq!(info.play_count, 4);
        assert_eq!(info.rating, 5);
        assert!(info.available);

        // Нулевые/отрицательные значения аудиопараметров не показываются.
        let mut empty = sample_details_row("C:/music/b.mp3");
        empty.sample_rate = Some(0);
        empty.bit_depth = Some(0);
        empty.channels = None;
        let info = library_info(&empty);
        assert_eq!(info.sample_rate, None);
        assert_eq!(info.bit_depth, None);
        assert_eq!(info.channels, None);
    }

    #[test]
    fn track_properties_keeps_library_when_file_missing() {
        let dir = std::env::temp_dir()
            .join("mmplayer-cmd-properties-missing")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("gone.flac");

        let row = sample_details_row(&missing.to_string_lossy());
        let properties = load_track_properties(7, &row);

        assert_eq!(properties.track_id, 7);
        assert_eq!(properties.library.title, "Трек");
        assert!(properties.file.is_none());
        let error = properties.file_error.expect("ошибка чтения файла");
        assert!(error.contains("открытие файла"), "неожиданная ошибка: {error}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn track_properties_reads_audio_file() {
        let dir = std::env::temp_dir()
            .join("mmplayer-cmd-properties-mp3")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("sample.mp3");

        // 10 MPEG1 Layer III 128 kbps 44100 Hz stereo frames (417 bytes each)
        let frame_len = 417usize;
        let frame_count = 10usize;
        let mut data = vec![0u8; frame_len * frame_count];
        for i in 0..frame_count {
            let off = i * frame_len;
            data[off] = 0xFF;
            data[off + 1] = 0xFB;
            data[off + 2] = 0x90;
            data[off + 3] = 0x00;
        }
        std::fs::write(&audio, &data).unwrap();

        let row = sample_details_row(&audio.to_string_lossy());
        let properties = load_track_properties(8, &row);

        assert!(properties.file_error.is_none());
        let file = properties.file.expect("свойства файла");
        assert_eq!(file.audio.sample_rate, Some(44_100));
        assert_eq!(file.audio.channels, Some(2));
        assert!(file.audio.duration_ms > 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encode_base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn read_cover_image_preview_encodes_png_and_rejects_bad_ext() {
        let dir = std::env::temp_dir()
            .join("mmplayer-cmd-cover-preview")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let png = dir.join("cover.png");
        std::fs::write(&png, b"\x89PNG\r\n").unwrap();
        let data_url = read_cover_image_preview(png.to_string_lossy().to_string()).unwrap();
        assert!(data_url.starts_with("data:image/png;base64,"));

        let txt = dir.join("not-image.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert!(read_cover_image_preview(txt.to_string_lossy().to_string()).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_matches_queue_rejects_stale_track_during_switch() {
        let mut snap = PlayerSnapshot {
            state: PlaybackState::Playing,
            track_id: Some(10),
            position_ms: 4_500,
            duration_ms: 180_000,
            volume: 1.0,
            shuffle: false,
            repeat: RepeatMode::Off,
            queue_len: 3,
            queue_pos: Some(1),
        };
        let queue = QueueSnapshot {
            track_ids: vec![10, 20, 30],
            current_index: Some(1),
            shuffle: false,
            repeat: RepeatMode::Off,
            revision: 4,
        };

        // Очередь уже на треке 20, а декодер ещё не закончил открывать его (в snap старый 10).
        assert!(!snapshot_matches_queue(&snap, &queue));

        // После активации декодера нового трека снимок и очередь синхронны.
        snap.track_id = Some(20);
        assert!(snapshot_matches_queue(&snap, &queue));

        // При пустой очереди (нет current_index) не блокируем события.
        let empty_queue = QueueSnapshot {
            track_ids: vec![],
            current_index: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            revision: 5,
        };
        assert!(snapshot_matches_queue(&snap, &empty_queue));
    }
}

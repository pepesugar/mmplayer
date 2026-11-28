//! Индексирование фонотеки: обход каталогов, чтение метаданных, запись в БД.
//!
//! Поток данных:
//! 1. [`collect_audio_files`] — обход каталога (`walkdir`), отбор поддерживаемых
//!    расширений (`flac | mp3 | opus | ogg`);
//! 2. [`parse_file`] — чтение тегов и аудио-свойств через `lofty`;
//! 3. [`scan_folder`] — параллельный разбор (`rayon`) + последовательная запись
//!    в БД в одной транзакции (SQLite не любит конкурентные записи).
//!
//! Неизменённые файлы (совпали `mtime_ms` и `file_size`) не перепарсиваются;
//! исчезнувшие файлы помечаются `available = 0` (отложенное удаление).

use crate::db::{self, TrackRecord};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue};
use rayon::prelude::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

/// Расширения аудиофайлов, поддерживаемые декодером (symphonia).
pub const SUPPORTED_EXTENSIONS: [&str; 4] = ["flac", "mp3", "opus", "ogg"];

/// Итог сканирования одной папки.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub missing: usize,
    pub failed: usize,
    pub total: usize,
}

/// Формат файла по расширению (нижний регистр, без точки).
/// Возвращает `None` для неподдерживаемых расширений.
pub fn extension_format(ext: &str) -> Option<&'static str> {
    SUPPORTED_EXTENSIONS
        .iter()
        .find(|supported| ext.eq_ignore_ascii_case(supported))
        .copied()
}

/// Собрать список аудиофайлов в каталоге.
/// `recursive = false` — только файлы непосредственно в каталоге.
pub fn collect_audio_files(root: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut walker = WalkDir::new(root).follow_links(false);
    if !recursive {
        walker = walker.max_depth(1);
    }
    walker
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let ext = entry.path().extension()?.to_str()?;
            if extension_format(ext).is_some() {
                Some(entry.into_path())
            } else {
                None
            }
        })
        .collect()
}

/// Время изменения файла в миллисекундах от начала эпохи.
pub fn mtime_ms(path: &Path) -> Option<i64> {
    let meta = std::fs::metadata(path).ok()?;
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// Прочитать метаданные одного файла в [`TrackRecord`].
/// При отсутствии тегов используются запасные значения (имя файла как заголовок).
pub fn parse_file(path: &Path) -> Result<TrackRecord, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(extension_format)
        .ok_or_else(|| "неподдерживаемое расширение".to_string())?
        .to_string();

    let probe = Probe::open(path).map_err(|e| format!("открытие файла: {e}"))?;
    let probe = probe
        .guess_file_type()
        .map_err(|e| format!("определение типа файла: {e}"))?;
    let file = probe.read().map_err(|e| format!("разбор аудио: {e}"))?;

    let properties = file.properties();
    let duration_ms = properties.duration().as_millis() as i64;
    let sample_rate = properties.sample_rate();
    let bit_depth = properties.bit_depth().map(|v| v as i64);
    let channels = properties.channels().map(|v| v as i64);

    let tag = file.primary_tag().or_else(|| file.first_tag());

    let title = tag
        .and_then(|t| t.title().map(|v| v.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Без названия")
                .to_string()
        });
    let artist = tag
        .and_then(|t| t.artist().map(|v| v.trim().to_string()))
        .filter(|s| !s.is_empty());
    let album = tag
        .and_then(|t| t.album().map(|v| v.trim().to_string()))
        .filter(|s| !s.is_empty());
    let year = tag.and_then(|t| {
        t.get_string(ItemKey::Year)
            .and_then(|s| s.trim().parse::<i64>().ok())
    });
    let disc_number = tag.and_then(|t| t.disk()).map(|d| d as i64);
    let track_number = tag.and_then(|t| t.track()).map(|n| n as i64);
    let genres: Vec<String> = tag
        .map(|t| {
            t.items()
                .filter(|item| item.key() == ItemKey::Genre)
                .filter_map(|item| match item.value() {
                    ItemValue::Text(s) => Some(s.trim().to_string()),
                    _ => None,
                })
                .filter(|g| !g.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let file_size = std::fs::metadata(path)
        .map(|m| m.len() as i64)
        .map_err(|e| format!("размер файла: {e}"))?;
    let mtime = mtime_ms(path).unwrap_or(0);

    Ok(TrackRecord {
        path: path.to_string_lossy().to_string(),
        title,
        artist,
        album,
        year,
        disc_number,
        track_number,
        format: ext,
        sample_rate: sample_rate.map(|v| v as i64),
        bit_depth,
        channels,
        duration_ms,
        file_size,
        mtime_ms: mtime,
        genres,
    })
}

/// Нормализованный корень папки для сравнения префиксов путей
/// (без хвостовых разделителей).
fn normalized_root(root: &Path) -> String {
    let s = root.to_string_lossy().to_string();
    s.trim_end_matches(['/', '\\']).to_string()
}

/// Проверить, что путь лежит внутри корня (строго глубже корня).
/// Корень нормализуется (без хвостовых разделителей), так что можно
/// передавать как сырой, так и нормализованный путь.
fn under_root(root: &str, path: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    let p = path.trim_end_matches(['/', '\\']);
    p.len() > root.len()
        && p.get(..root.len()) == Some(root)
        && matches!(p.get(root.len()..root.len() + 1), Some(s) if s == "/" || s == "\\")
}

/// Просканировать папку фонотеки и записать результат в БД.
///
/// * `recursive` — обходить подкаталоги;
/// * `on_progress` — периодический callback `(обработано, всего)` для UI.
pub fn scan_folder(
    conn: &mut Connection,
    root: &Path,
    recursive: bool,
    on_progress: &dyn Fn(usize, usize),
) -> Result<ScanResult, String> {
    let root_norm = normalized_root(root);
    let files = collect_audio_files(root, recursive);
    let total = files.len();

    // Существующие записи: path -> (mtime_ms, file_size) — для пропуска
    // неизменённых файлов и пометки исчезнувших как unavailable.
    let existing = db::existing_file_state(conn).map_err(|e| e.to_string())?;

    let mut unchanged_paths: Vec<String> = Vec::new();
    let mut to_parse: Vec<PathBuf> = Vec::new();
    for path in &files {
        let key = path.to_string_lossy().to_string();
        let mtime = mtime_ms(path).unwrap_or(0);
        let size = std::fs::metadata(path)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        match existing.get(&key) {
            Some(&(old_mtime, old_size)) if old_mtime == mtime && old_size == size => {
                unchanged_paths.push(key);
            }
            _ => to_parse.push(path.clone()),
        }
    }

    // Параллельный разбор метаданных (CPU-bound, лучшее из lofty на каждый файл).
    let mut failed = 0usize;
    let mut records: Vec<TrackRecord> = Vec::with_capacity(to_parse.len());
    let progress_every = total.max(1) / 20 + 1;
    let mut processed = 0usize;
    for chunk in to_parse.chunks(progress_every.max(1)) {
        let chunk_len = chunk.len();
        let parsed: Vec<Result<TrackRecord, String>> = chunk
            .par_iter()
            .map(|path| parse_file(path))
            .collect();
        for res in parsed {
            match res {
                Ok(rec) => records.push(rec),
                Err(_) => failed += 1,
            }
        }
        processed += chunk_len;
        on_progress(processed, total);
    }

    // Запись в БД — одной транзакцией.
    let tx = conn
        .transaction()
        .map_err(|e| format!("открытие транзакции: {e}"))?;
    let mut added = 0usize;
    let mut updated = 0usize;
    for rec in &records {
        let artist_id = db::get_or_create_artist(&tx, rec.artist.as_deref().unwrap_or(""))
            .map_err(|e| e.to_string())?;
        let album_id = db::get_or_create_album(
            &tx,
            rec.album.as_deref().unwrap_or(""),
            artist_id,
            rec.year,
        )
        .map_err(|e| e.to_string())?;
        let (_, created) = db::upsert_track(&tx, rec, artist_id, album_id)
            .map_err(|e| e.to_string())?;
        if created {
            added += 1;
        } else {
            updated += 1;
        }
    }

    // Файлы, исчезнувшие с диска: помечаем available = 0.
    let mut missing = 0usize;
    {
        let mut missing_paths: Vec<String> = Vec::new();
        for tracked in existing.keys() {
            if under_root(&root_norm, tracked) {
                missing_paths.push(tracked.clone());
            }
        }
        let _ = &missing_paths;
        // Пометить недостающие: все отслеженные в этой папке, кроме тех,
        // что были найдены при этом сканировании.
        let scanned: std::collections::HashSet<String> = files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        for path in &missing_paths {
            if !scanned.contains(path.as_str()) {
                missing += tx
                    .execute(
                        "UPDATE tracks SET available = 0 WHERE path = ?1 AND available = 1",
                        [path],
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    tx.commit().map_err(|e| format!("commit: {e}"))?;

    Ok(ScanResult {
        added,
        updated,
        unchanged: unchanged_paths.len(),
        missing,
        failed,
        total,
    })
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Создать уникальную временную папку для теста.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("mmplayer-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extension_format_matches_case_insensitively() {
        assert_eq!(extension_format("flac"), Some("flac"));
        assert_eq!(extension_format("MP3"), Some("mp3"));
        assert_eq!(extension_format("Opus"), Some("opus"));
        assert_eq!(extension_format("ogg"), Some("ogg"));
        assert_eq!(extension_format("txt"), None);
        assert_eq!(extension_format(""), None);
    }

    #[test]
    fn under_root_checks_boundaries() {
        assert!(under_root("C:\\music", "C:\\music\\a.mp3"));
        assert!(under_root("C:\\music\\", "C:\\music\\a.mp3"));
        assert!(under_root("C:\\music", "C:\\music\\sub\\a.mp3")); // вложенный — тоже внутри
        // Похожий по префиксу, но другой каталог — НЕ внутри.
        assert!(!under_root("C:\\music", "C:\\music2\\a.mp3"));
        assert!(!under_root("C:\\music", "C:\\music"));
        assert!(!under_root("C:\\music", "D:\\music\\a.mp3"));
    }

    #[test]
    fn collect_audio_files_recursive_and_flat() {
        let dir = temp_dir("collect");
        fs::write(dir.join("a.mp3"), b"not really audio").unwrap();
        fs::write(dir.join("b.txt"), b"skip me").unwrap();
        fs::write(dir.join("c.FLAC"), b"uppercase ext").unwrap();
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("d.ogg"), b"nested").unwrap();

        let flat = collect_audio_files(&dir, false);
        let mut flat_names: Vec<String> = flat
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        flat_names.sort();
        assert_eq!(flat_names, vec!["a.mp3", "c.FLAC"]);

        let deep = collect_audio_files(&dir, true);
        let deep_names: Vec<String> = deep
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        let mut deep_names = deep_names;
        deep_names.sort();
        assert_eq!(deep_names, vec!["a.mp3", "c.FLAC", "d.ogg"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_file_reports_error_on_garbage() {
        let dir = temp_dir("parse");
        let path = dir.join("broken.mp3");
        fs::write(&path, b"this is not an mp3 file").unwrap();
        assert!(parse_file(&path).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_marks_missing_files_unavailable() {
        let dir = temp_dir("scan");
        // Папка без аудиофайлов: сканирование проходит и находит 0 треков,
        // при этом существующие треки этой папки в БД помечаются unavailable.
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        let rec = TrackRecord {
            path: dir.join("gone.mp3").to_string_lossy().to_string(),
            title: "Исчезнувший".into(),
            artist: Some("Артист".into()),
            album: Some("Альбом".into()),
            year: None,
            disc_number: None,
            track_number: None,
            format: "mp3".into(),
            sample_rate: Some(44100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 1000,
            file_size: 100,
            mtime_ms: 0,
            genres: vec![],
        };
        db::upsert_track(&conn, &rec, None, None).unwrap();

        let result = scan_folder(&mut conn, &dir, true, &|_, _| {}).unwrap();
        assert_eq!(result.total, 0);
        assert_eq!(result.missing, 1);

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert!(!items[0].available, "исчезнувший файл должен стать unavailable");
        let _ = fs::remove_dir_all(&dir);
    }
}

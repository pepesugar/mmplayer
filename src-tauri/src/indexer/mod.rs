//! Индексирование фонотеки: обход каталогов, чтение метаданных, запись в БД.
//!
//! Поток данных:
//! 1. [`collect_audio_files`] — обход каталога (`walkdir`), отбор поддерживаемых
//!    расширений (`flac | mp3 | opus | ogg`);
//! 2. [`parse_file`] — чтение тегов и аудио-свойств через `lofty`;
//! 3. [`scan_folder`] — параллельный разбор (`rayon`) + последовательная запись
//!    в БД в одной транзакции (SQLite не любит конкурентные записи).
//!
//! Неизменённые файлы (совпали `mtime_ms`, `file_size` и `available == 1`)
//! не перепарсиваются; совпавшие с `available = 0` перепарсиваются повторно,
//! чтобы `upsert_track` вернул файлу `available = 1`; исчезнувшие файлы
//! помечаются `available = 0` (отложенное удаление).

use crate::db::{self, TrackRecord};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue, Tag};
use rayon::prelude::*;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

mod covers;
pub mod artist_split;
pub mod properties;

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

/// Технические аудиосвойства, извлечённые напрямую из файла через `lofty`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedAudioInfo {
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

/// Прочитать технические аудиосвойства одного файла (битрейт, частота, разрядность, каналы).
pub fn probe_audio_info(path: &Path) -> Option<ProbedAudioInfo> {
    let probe = Probe::open(path).ok()?.guess_file_type().ok()?;
    let file = probe.read().ok()?;
    let props = file.properties();
    let bitrate_kbps = props
        .audio_bitrate()
        .filter(|&v| v > 0)
        .or_else(|| props.overall_bitrate().filter(|&v| v > 0));
    Some(ProbedAudioInfo {
        bitrate_kbps,
        sample_rate: props.sample_rate().filter(|&v| v > 0),
        bit_depth: props.bit_depth().filter(|&v| v > 0),
        channels: props.channels().filter(|&v| v > 0),
    })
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

/// Пути доступных треков из дроблёных альбомов: одно название альбома без
/// учёта регистра у нескольких исполнителей. Используется для одноразовой
/// миграции старой группировки альбомов (по исполнителю трека) на
/// группировку по исполнителю альбома. Ошибки чтения БД игнорируются —
/// миграция оптимистичная и повторится при следующем скане.
fn fragmented_album_track_paths(conn: &Connection) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    let queried: Result<(), rusqlite::Error> = (|| {
        let titles: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT LOWER(title) FROM albums
                 GROUP BY LOWER(title)
                 HAVING COUNT(DISTINCT artist_id) > 1",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut stmt = conn.prepare(
            "SELECT t.path FROM tracks t
             JOIN albums a ON a.id = t.album_id
             WHERE t.available = 1 AND LOWER(a.title) = ?1",
        )?;
        for title in &titles {
            let rows = stmt.query_map([title], |r| r.get::<_, String>(0))?;
            for row in rows {
                result.push(row?);
            }
        }
        Ok(())
    })();
    let _ = queried;
    result
}

/// Время изменения файла в миллисекундах от начала эпохи.
pub fn mtime_ms(path: &Path) -> Option<i64> {    let meta = std::fs::metadata(path).ok()?;
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// Разобрать значения жанра из тега на отдельные названия.
/// Границы жанров: нативный разделитель многозначных тегов `\0` (ID3v2 / Vorbis)
/// и точка с запятой (`;`), часто используемая теггерами. Прочие символы
/// считаются частью названия («Pop/Rock» — один жанр). Пробелы по краям
/// убираются, дубликаты (без учёта регистра) и пустые значения отбрасываются.
pub(crate) fn parse_genres(values: &[String]) -> Vec<String> {
    let mut genres: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for value in values {
        for part in value.split(['\0', ';']) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if !seen.insert(part.to_lowercase()) {
                continue;
            }
            genres.push(part.to_string());
        }
    }
    genres
}

/// Разобрать числовое значение ReplayGain-тега: усиление вида «-7.89 dB»
/// или пик вида «0.99». Берём первый токен строки — остальное (единица
/// измерения) игнорируем.
fn parse_rg_value(value: &str) -> Option<f64> {
    value.split_whitespace().next()?.parse::<f64>().ok()
}

/// Разобрать усиление R128 (Q7.8, целое в тексте) в ReplayGain-эквивалент.
/// Референс R128 — −23 LUFS против −18 LUFS у ReplayGain, поэтому к значению
/// добавляется +5 дБ: дБ = Q7.8 / 256 + 5.0.
fn parse_r128_gain_db(value: &str) -> Option<f64> {
    let raw: i64 = value.trim().parse().ok()?;
    Some(raw as f64 / 256.0 + 5.0)
}

/// Усиление ReplayGain из тега: сначала нативный RG-ключ, при отсутствии —
/// R128-ключ (Opus), переведённый в RG-эквивалент.
fn rg_gain_from_tag(tag: &Tag, rg_key: ItemKey, r128_key: ItemKey) -> Option<f64> {
    tag.get_string(rg_key)
        .and_then(parse_rg_value)
        .or_else(|| tag.get_string(r128_key).and_then(parse_r128_gain_db))
}

/// Извлечь ReplayGain из тегов: (track_gain_db, album_gain_db, track_peak,
/// album_peak). Для R128-тегов усиление уже нормализовано к RG-эквиваленту;
/// пики читаются только из ReplayGain-тегов.
pub(crate) fn extract_replay_gain(
    tag: Option<&Tag>,
) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let Some(tag) = tag else {
        return (None, None, None, None);
    };
    let track_gain = rg_gain_from_tag(tag, ItemKey::ReplayGainTrackGain, ItemKey::R128TrackGain);
    let album_gain = rg_gain_from_tag(tag, ItemKey::ReplayGainAlbumGain, ItemKey::R128AlbumGain);
    let track_peak = tag
        .get_string(ItemKey::ReplayGainTrackPeak)
        .and_then(parse_rg_value);
    let album_peak = tag
        .get_string(ItemKey::ReplayGainAlbumPeak)
        .and_then(parse_rg_value);
    (track_gain, album_gain, track_peak, album_peak)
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
    // Исполнитель(и) из тега Artist (TPE1 / ARTIST).
    // Нативные многозначные теги (несколько значений, а также \0-разделённые
    // значения внутри одного ID3v2-фрейма) уже разбиты теггером — их не режем.
    let mut artist_values: Vec<String> = Vec::new();
    if let Some(tag) = tag {
        for value in tag.get_strings(ItemKey::TrackArtist) {
            for part in value.split('\0') {
                let part = part.trim();
                if !part.is_empty() && !artist_values.iter().any(|v| v.eq_ignore_ascii_case(part)) {
                    artist_values.push(part.to_string());
                }
            }
        }
    }
    let artist = match artist_values.len() {
        0 => None,
        1 => artist_values.pop(),
        _ => Some(artist_values.join(", ")),
    };
    // Исполнитель альбома (TPE2 в ID3v2 / ALBUMARTIST в Vorbis-комментариях).
    let album_artist = tag
        .and_then(|t| t.get_string(ItemKey::AlbumArtist).map(|v| v.trim().to_string()))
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
            let raw: Vec<String> = t
                .items()
                .filter(|item| item.key() == ItemKey::Genre)
                .filter_map(|item| match item.value() {
                    // \0-разделители и «;» внутри строки разберёт parse_genres.
                    ItemValue::Text(s) => Some(s.to_string()),
                    _ => None,
                })
                .collect();
            parse_genres(&raw)
        })
        .unwrap_or_default();

    let (rg_track_gain_db, rg_album_gain_db, rg_track_peak, rg_album_peak) =
        extract_replay_gain(tag);

    let file_size = std::fs::metadata(path)
        .map(|m| m.len() as i64)
        .map_err(|e| format!("размер файла: {e}"))?;
    let mtime = mtime_ms(path).unwrap_or(0);

    Ok(TrackRecord {
        path: path.to_string_lossy().to_string(),
        title,
        artist,
        // Пусто — разделение строки тега выполнит upsert_track с учётом
        // настроек; непусто — нативные многозначные значения теггера.
        artists: if artist_values.len() > 1 {
            artist_values.clone()
        } else {
            Vec::new()
        },
        album_artist,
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
        rg_track_gain_db,
        rg_album_gain_db,
        rg_track_peak,
        rg_album_peak,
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

fn maybe_update_album_cover(
    conn: &Connection,
    covers_dir: Option<&Path>,
    album_id: Option<i64>,
    audio_path: &Path,
    mtime_ms: i64,
) -> Result<(), String> {
    let Some(album_id) = album_id else { return Ok(()); };
    let Some(covers_dir) = covers_dir else { return Ok(()); };
    let new_hash = covers::source_hash(audio_path, mtime_ms);
    let state = db::get_album_cover_state(conn, album_id).map_err(|e| e.to_string())?;
    if let Some((Some(cover_path), Some(old_hash))) = state {
        if old_hash == new_hash && std::path::Path::new(&cover_path).exists() {
            return Ok(());
        }
    }
    match covers::extract_cover(audio_path, covers_dir).map_err(|e| e.to_string())? {
        Some(cover_path) => db::set_album_cover(conn, album_id, Some(&cover_path), Some(&new_hash))
            .map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Существующие записи: path -> (mtime_ms, file_size, available, needs_rg).
/// `needs_rg` — у трека ещё не заполнен `rg_track_gain_db` (теги ReplayGain
/// появились в схеме v7, старые записи нужно перепарсить). Используется
/// индексатором, чтобы не перепарсивать неизменённые доступные файлы
/// и при этом восстанавливать файлы, вернувшиеся после пометки unavailable.
fn existing_file_state(
    conn: &Connection,
) -> Result<HashMap<String, (i64, i64, bool, bool)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT path, mtime_ms, file_size, available,
                    rg_track_gain_db IS NULL
             FROM tracks",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            let path: String = row.get(0)?;
            let mtime: i64 = row.get(1)?;
            let size: i64 = row.get(2)?;
            let available: i64 = row.get(3)?;
            let needs_rg: i64 = row.get(4)?;
            Ok((path, (mtime, size, available != 0, needs_rg != 0)))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<HashMap<_, _>, _>>()
        .map_err(|e| e.to_string())
}

/// Просканировать папку фонотеки и записать результат в БД.
///
/// * `recursive` — обходить подкаталоги;
/// * `on_progress` — периодический callback `(обработано, всего)` для UI.
pub fn scan_folder(
    conn: &mut Connection,
    root: &Path,
    recursive: bool,
    covers_dir: Option<&Path>,
    on_progress: &dyn Fn(usize, usize),
) -> Result<ScanResult, String> {
    let root_norm = normalized_root(root);
    let files = collect_audio_files(root, recursive);
    let total = files.len();

    // Существующие записи: path -> (mtime_ms, file_size, available, needs_rg) —
    // для пропуска неизменённых доступных файлов и пометки исчезнувших как
    // unavailable.
    let existing = existing_file_state(conn)?;

    // Бэкфилл ReplayGain: пока флага нет, файлы без RG-колонок перепарсиваются
    // даже без изменения файла. Флаг выставляется после успешного скана.
    let rg_backfill_done = db::get_setting(conn, "rg_backfill_done")
        .ok()
        .flatten()
        .as_deref()
        == Some("1");

    let mut unchanged_paths: Vec<String> = Vec::new();
    let mut to_parse: Vec<PathBuf> = Vec::new();
    for path in &files {
        let key = path.to_string_lossy().to_string();
        let mtime = mtime_ms(path).unwrap_or(0);
        let size = std::fs::metadata(path)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        match existing.get(&key) {
            Some(&(old_mtime, old_size, old_available, needs_rg))
                if old_mtime == mtime
                    && old_size == size
                    && old_available
                    && (rg_backfill_done || !needs_rg) =>
            {
                unchanged_paths.push(key);
            }
            // Файл новый, изменился, ранее был помечен unavailable или ждёт
            // бэкфилла ReplayGain — нужен parse, чтобы upsert_track
            // восстановил available = 1 и RG-колонки.
            _ => to_parse.push(path.clone()),
        }
    }

    // Параллельный разбор метаданных (CPU-bound, лучшее из lofty на каждый файл).
    let mut failed = 0usize;
    let mut records: Vec<TrackRecord> = Vec::with_capacity(to_parse.len());

    // Миграция дроблёных альбомов: старые БД группировали альбомы по исполнителю
    // трека. Если у одного названия альбома (без учёта регистра) несколько
    // исполнителей — перепарсиваем его доступные файлы, чтобы перегруппировать
    // их по исполнителю альбома (Album Artist / фолбэк по папке). Файлы, которые
    // и так парсятся в этом скане, повторно не читаются.
    let to_parse_keys: std::collections::HashSet<String> = to_parse
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let migration_paths = fragmented_album_track_paths(conn);
    let migration_to_parse: Vec<PathBuf> = migration_paths
        .iter()
        .filter(|p| !to_parse_keys.contains(p.as_str()))
        .map(PathBuf::from)
        .collect();
    for chunk in migration_to_parse.chunks(64) {
        let parsed: Vec<Result<TrackRecord, String>> =
            chunk.par_iter().map(|path| parse_file(path)).collect();
        for res in parsed {
            match res {
                Ok(rec) => records.push(rec),
                Err(_) => failed += 1,
            }
        }
    }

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
    // Неизменённые файлы тоже считаются обработанными, иначе финальное
    // событие progress не дойдёт до total. Когда файлов нет, событий не шлём.
    processed += unchanged_paths.len();
    if total > 0 {
        on_progress(processed, total);
    }

    // Запись в БД — одной транзакцией.
    // Детерминированная регруппировка альбомов: исполнитель альбома выбирается
    // большинством тегов TPE2 (Album Artist) треков группы (папка + название
    // альбома) в отсортированном по пути порядке; при равенстве голосов —
    // лексикографически меньший. Для треков без тега Album Artist — фолбэк:
    // первый исполнитель трека группы.
    let mut album_artist_votes: HashMap<(String, String), HashMap<String, usize>> = HashMap::new();
    let mut album_artist_fallback: HashMap<(String, String), String> = HashMap::new();
    let mut ordered: Vec<&TrackRecord> = records.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    for rec in ordered {
        let (Some(album), Some(artist)) = (&rec.album, &rec.artist) else {
            continue;
        };
        let dir = std::path::Path::new(&rec.path)
            .parent()
            .map(|d| d.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let key = (dir, album.to_lowercase());
        album_artist_fallback
            .entry(key.clone())
            .or_insert_with(|| artist.clone());
        if let Some(tpe2) = rec.album_artist.as_deref() {
            let tpe2 = tpe2.trim();
            if !tpe2.is_empty() {
                *album_artist_votes
                    .entry(key)
                    .or_default()
                    .entry(tpe2.to_string())
                    .or_insert(0) += 1;
            }
        }
    }
    // Мажоритарный TPE2 на группу: максимум голосов, при равенстве —
    // лексикографически меньшее имя.
    let mut album_artist_majority: HashMap<(String, String), String> = HashMap::new();
    for (key, votes) in album_artist_votes {
        if let Some((name, _)) = votes
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        {
            album_artist_majority.insert(key, name);
        }
    }

    // Транзакция дробится на батчи: долгий скан не держит блокировку записи
    // на всю папку, поэтому параллельные записи UI (лайки, плейлисты, история
    // прослушиваний) не упираются в SQLITE_BUSY (busy_timeout 5 с).
    const SCAN_COMMIT_BATCH: usize = 256;
    let mut added = 0usize;
    let mut updated = 0usize;

    fn apply_record(
        conn: &Connection,
        rec: &TrackRecord,
        album_artist_majority: &HashMap<(String, String), String>,
        album_artist_fallback: &HashMap<(String, String), String>,
        covers_dir: Option<&Path>,
    ) -> Result<bool, String> {
        // Основной исполнитель трека: первый из разделённого списка артистов
        // (нативные многозначные теги либо разделение строки тега).
        let primary_artist = {
            let names = db::track_artist_names(conn, rec);
            names
                .first()
                .map(|n| db::get_or_create_artist(conn, n).map_err(|e| e.to_string()))
                .transpose()?
                .flatten()
        };
        let artist_id = match primary_artist {
            Some(id) => Some(id),
            // Разбор не дал ни одного имени (пустой тег) — прежнее поведение:
            // создать артиста из «сырой» строки, чтобы не терять информацию.
            None => db::get_or_create_artist(conn, rec.artist.as_deref().unwrap_or(""))
                .map_err(|e| e.to_string())?,
        };
        // Исполнитель альбома: мажоритарный TPE2 группы -> первый исполнитель
        // трека по папке -> исполнитель трека.
        let album_artist_name = {
            let dir = std::path::Path::new(&rec.path)
                .parent()
                .map(|d| d.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let majority = rec
                .album
                .as_deref()
                .and_then(|album| {
                    album_artist_majority
                        .get(&(dir.clone(), album.to_lowercase()))
                        .cloned()
                });
            majority
                .or_else(|| {
                    let album = rec.album.as_deref()?.to_lowercase();
                    album_artist_fallback.get(&(dir, album)).cloned()
                })
                .or_else(|| rec.artist.clone())
        };
        // Основной исполнитель альбома: мажоритарный TPE2 (либо fallback)
        // делится как список, берём первое имя — согласовано с миграцией v3.
        let album_artist_names =
            db::album_artist_names(conn, album_artist_name.as_deref().unwrap_or(""));
        let album_artist_primary = album_artist_names
            .first()
            .cloned()
            .unwrap_or_else(|| album_artist_name.clone().unwrap_or_default());
        let album_artist_id =
            db::get_or_create_artist(conn, &album_artist_primary).map_err(|e| e.to_string())?;
        let album_id = db::get_or_create_album(
            conn,
            rec.album.as_deref().unwrap_or(""),
            album_artist_id,
            rec.year,
        )
        .map_err(|e| e.to_string())?;
        // Полный список исполнителей альбома (порядок тега ALBUMARTIST) —
        // для отображения совместного альбома всеми участниками.
        if let Some(aid) = album_id {
            db::update_album_artists(conn, aid, &album_artist_names).map_err(|e| e.to_string())?;
        }
        let (_, created) = db::upsert_track(conn, rec, artist_id, album_id)
            .map_err(|e| e.to_string())?;
        maybe_update_album_cover(conn, covers_dir, album_id, Path::new(&rec.path), rec.mtime_ms)?;
        Ok(created)
    }

    for chunk in records.chunks(SCAN_COMMIT_BATCH) {
        let tx = conn
            .transaction()
            .map_err(|e| format!("открытие транзакции: {e}"))?;
        for rec in chunk {
            let created = apply_record(
                &tx,
                rec,
                &album_artist_majority,
                &album_artist_fallback,
                covers_dir,
            )?;
            if created {
                added += 1;
            } else {
                updated += 1;
            }
        }
        tx.commit().map_err(|e| format!("commit: {e}"))?;
    }

    // Финальная фаза (backfill обложек, пометка отсутствующих, чистка сирот) —
    // одной короткой транзакцией после батчей upsert.
    let tx = conn
        .transaction()
        .map_err(|e| format!("открытие транзакции: {e}"))?;

    // Backfill covers for unchanged files whose album has no cover yet.
    let mut stmt = tx
        .prepare("SELECT album_id FROM tracks WHERE path = ?1")
        .map_err(|e| e.to_string())?;
    for path in &unchanged_paths {
        let mtime = existing.get(path).map(|(m, _, _, _)| *m).unwrap_or(0);
        let album_id: Option<i64> = stmt
            .query_row([path], |r| r.get::<_, Option<i64>>(0))
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })
            .map_err(|e| e.to_string())?;
        maybe_update_album_cover(&tx, covers_dir, album_id, Path::new(path), mtime)?;
    }
    stmt.finalize().map_err(|e| e.to_string())?;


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

    // Очистка осиротевших справочников: после регруппировки по исполнителю
    // альбома старые строки альбомов остаются без треков. Удаляем альбомы,
    // у которых не осталось ДОСТУПНЫХ треков (недоступные не удерживают
    // карточку альбома), и исполнителей без треков и альбомов.
    tx.execute(
        "DELETE FROM albums WHERE NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.album_id = albums.id AND tracks.available = 1)",
        [],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM artists WHERE NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM albums WHERE albums.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM track_artists WHERE track_artists.artist_id = artists.id)",
        [],
    )
    .map_err(|e| e.to_string())?;

    tx.commit().map_err(|e| format!("commit: {e}"))?;

    // Бэкфилл ReplayGain завершён: следующий скан пропустит неизменённые
    // файлы, даже если у них нет RG-тегов.
    if let Err(e) = db::set_setting(conn, "rg_backfill_done", "1") {
        // Не срываем результат скана: флаг просто выставится в следующий раз.
        let _ = e;
    }

    Ok(ScanResult {
        added,
        updated,
        unchanged: unchanged_paths.len(),
        missing,
        failed,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::tag::TagExt;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn parse_genres_splits_null_and_semicolon() {
        let values = vec!["Pop\0Rock".to_string(), "Jazz;  Ambient ".to_string()];
        assert_eq!(parse_genres(&values), vec!["Pop", "Rock", "Jazz", "Ambient"]);
    }

    #[test]
    fn parse_genres_dedups_case_insensitive_and_drops_empty() {
        let values = vec!["Rock; ".to_string(), "\0".to_string(), "rock".to_string()];
        assert_eq!(parse_genres(&values), vec!["Rock"]);
    }

    #[test]
    fn parse_genres_keeps_slash_inside_name() {
        let values = vec!["Pop/Rock".to_string()];
        assert_eq!(parse_genres(&values), vec!["Pop/Rock"]);
    }

    #[test]
    fn parse_genres_empty_input() {
        assert!(parse_genres(&[]).is_empty());
        assert!(parse_genres(&["  ".to_string()]).is_empty());
    }

    #[test]
    fn parse_rg_value_reads_first_token() {
        assert_eq!(parse_rg_value("-7.89 dB"), Some(-7.89));
        assert_eq!(parse_rg_value("+3.1 dB"), Some(3.1));
        assert_eq!(parse_rg_value("0.977"), Some(0.977));
        assert_eq!(parse_rg_value(""), None);
        assert_eq!(parse_rg_value("garbage"), None);
    }

    #[test]
    fn parse_r128_gain_db_converts_q78_with_lufs_offset() {
        // −1374 в Q7.8 = −5.3671875 дБ относительно −23 LUFS;
        // RG-референс −18 LUFS даёт −0.3671875 дБ.
        assert!((parse_r128_gain_db("-1374").unwrap() + 0.3671875).abs() < 1e-9);
        assert!((parse_r128_gain_db("0").unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(parse_r128_gain_db("nan"), None);
    }

    #[test]
    fn extract_replay_gain_reads_rg_and_r128_keys() {
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::VorbisComments);
        tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.5 dB".to_string());
        tag.insert_text(ItemKey::ReplayGainAlbumGain, "-2.0 dB".to_string());
        tag.insert_text(ItemKey::ReplayGainTrackPeak, "0.88".to_string());
        let (t_gain, a_gain, t_peak, a_peak) = extract_replay_gain(Some(&tag));
        assert_eq!(t_gain, Some(-6.5));
        assert_eq!(a_gain, Some(-2.0));
        assert_eq!(t_peak, Some(0.88));
        assert_eq!(a_peak, None);

        // Нет RG-ключей — используются R128 (Opus), нормализованные к RG.
        let mut opus = lofty::tag::Tag::new(lofty::tag::TagType::VorbisComments);
        opus.insert_text(ItemKey::R128TrackGain, "-1374".to_string());
        opus.insert_text(ItemKey::R128AlbumGain, "256".to_string());
        let (t_gain, a_gain, t_peak, a_peak) = extract_replay_gain(Some(&opus));
        assert!((t_gain.unwrap() + 0.3671875).abs() < 1e-9);
        assert!((a_gain.unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(t_peak, None);
        assert_eq!(a_peak, None);

        // Нет тегов вообще.
        assert_eq!(extract_replay_gain(None), (None, None, None, None));
    }

    #[test]
    fn parse_file_reads_replaygain_tags_from_mp3() {
        let dir = temp_dir("rg-tags");
        let path = dir.join("track.mp3");
        write_minimal_mp3(&path);
        {
            use lofty::config::WriteOptions;
            use lofty::tag::{Tag, TagType};
            let mut tag = Tag::new(TagType::Id3v2);
            tag.insert_text(ItemKey::ReplayGainTrackGain, "-7.89 dB".to_string());
            tag.insert_text(ItemKey::ReplayGainAlbumGain, "-3.21 dB".to_string());
            tag.insert_text(ItemKey::ReplayGainTrackPeak, "0.92".to_string());
            tag.insert_text(ItemKey::ReplayGainAlbumPeak, "0.95".to_string());
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
        }

        let rec = parse_file(&path).unwrap();
        assert_eq!(rec.rg_track_gain_db, Some(-7.89));
        assert_eq!(rec.rg_album_gain_db, Some(-3.21));
        assert_eq!(rec.rg_track_peak, Some(0.92));
        assert_eq!(rec.rg_album_peak, Some(0.95));

        // Запись в БД и чтение обратно (roundtrip).
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        db::upsert_track(&conn, &rec, None, None).unwrap();
        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].rg_track_gain_db, Some(-7.89));
        assert_eq!(items[0].rg_album_gain_db, Some(-3.21));
        assert_eq!(items[0].rg_track_peak, Some(0.92));
        assert_eq!(items[0].rg_album_peak, Some(0.95));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_backfills_replaygain_for_existing_files() {
        let dir = temp_dir("rg-backfill");
        let path = dir.join("track.mp3");
        write_minimal_mp3(&path);

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        // Первый скан: файл парсится, RG-тегов нет — колонки остаются NULL,
        // флаг бэкфилла выставляется.
        let first = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(first.added, 1);
        let after = db::get_setting(&conn, "rg_backfill_done").unwrap();
        assert_eq!(after.as_deref(), Some("1"));

        // Теперь файл получает RG-теги без изменения mtime/size — записи
        // должны перепарситься при следующем скане (бэкфилл уже завершён,
        // но файл изменён: размер вырос из-за добавленного тега).
        {
            use lofty::config::WriteOptions;
            use lofty::tag::{Tag, TagType};
            let mut tag = Tag::new(TagType::Id3v2);
            tag.insert_text(ItemKey::ReplayGainTrackGain, "-5 dB".to_string());
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
        }
        let second = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(second.updated, 1, "изменённый файл должен перепарситься");
        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items[0].rg_track_gain_db, Some(-5.0));

        // Следующий скан без изменений — файл пропускается.
        let third = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(third.unchanged, 1, "неизменённый файл должен пропускаться");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Создать уникальную временную папку для теста.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("mmplayer-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Создать минимальный валидный MP3-файл, который lofty сможет распарсить:
    /// MPEG1 Layer III, 128 kbps, 44.1 kHz, stereo, без CRC. Несколько кадров
    /// дают парсеру уверенность, что поток корректен.
    fn write_minimal_mp3(path: &Path) {
        // Длина кадра = (144 * 128000) / 44100 = 417 байт.
        let frame_len = 417usize;
        let frame_count = 10usize;
        let mut data = vec![0u8; frame_len * frame_count];
        for i in 0..frame_count {
            let off = i * frame_len;
            // Синхрослово + MPEG1 + Layer III + отсутствие CRC (0xFB = 1111 1011:
            // версия 11 = MPEG1, layer 01 = III, protection 1). Формула длины кадра
            // 144*bitrate/sample ниже верна именно для MPEG1.
            data[off] = 0xFF;
            data[off + 1] = 0xFB;
            // Битрейт 128 kbps (индекс 9), частота 44.1 kHz (индекс 0), без padding.
            data[off + 2] = 0x90;
            // Стерео, без флагов.
            data[off + 3] = 0x00;
        }
        fs::write(path, &data).unwrap();
    }

    /// Установить mtime файла в заданное количество миллисекунд от эпохи.
    fn set_file_mtime_ms(path: &Path, mtime_ms: i64) {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_millis(mtime_ms as u64);
        let file = fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap();
        file.set_times(fs::FileTimes::new().set_modified(mtime))
            .unwrap();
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
            artists: Vec::new(),
            album_artist: None,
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
            rg_track_gain_db: None,
            rg_album_gain_db: None,
            rg_track_peak: None,
            rg_album_peak: None,
        };
        db::upsert_track(&conn, &rec, None, None).unwrap();

        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.total, 0);
        assert_eq!(result.missing, 1);

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert!(!items[0].available, "исчезнувший файл должен стать unavailable");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_restores_unavailable_file_with_same_mtime() {
        let dir = temp_dir("restore");
        let path = dir.join("track.mp3");
        write_minimal_mp3(&path);

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        // Первое сканирование добавляет трек.
        let first = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(first.added, 1, "трек должен быть добавлен");

        let stored_size = db::list_tracks(&conn, 10).unwrap()[0].file_size;
        let stored_mtime: i64 = conn
            .query_row(
                "SELECT mtime_ms FROM tracks WHERE path = ?1",
                [path.to_string_lossy().to_string()],
                |r| r.get(0),
            )
            .unwrap();

        // Удаляем файл и помечаем unavailable.
        fs::remove_file(&path).unwrap();
        let second = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(second.missing, 1, "файл должен быть помечен missing");
        let missing = db::list_tracks(&conn, 10).unwrap();
        assert!(
            !missing[0].available,
            "после удаления трек должен стать unavailable"
        );

        // Восстанавливаем файл с ТЕМ ЖЕ mtime и размером.
        write_minimal_mp3(&path);
        set_file_mtime_ms(&path, stored_mtime);
        let restored_size = fs::metadata(&path).unwrap().len() as i64;
        assert_eq!(
            restored_size, stored_size,
            "восстановленный файл должен совпадать по размеру"
        );

        // Повторное сканирование должно распарсить файл и восстановить available = 1,
        // несмотря на совпадение mtime и размера.
        let third = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(
            third.updated, 1,
            "восстановленный файл должен быть обновлён"
        );
        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 1);
        assert!(
            items[0].available,
            "восстановленный файл должен снова стать available"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_emits_final_progress_for_unchanged_files() {
        let dir = temp_dir("progress");
        let path = dir.join("track.mp3");
        // Содержимое не важно: трек уже есть в БД с совпадающим mtime/size,
        // поэтому parse не вызывается.
        fs::write(&path, b"anything").unwrap();

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        let mtime = mtime_ms(&path).unwrap_or(0);
        let size = fs::metadata(&path).unwrap().len() as i64;
        let rec = TrackRecord {
            path: path.to_string_lossy().to_string(),
            title: "Существующий".into(),
            artist: Some("Артист".into()),
            artists: Vec::new(),
            album_artist: None,
            album: Some("Альбом".into()),
            year: None,
            disc_number: None,
            track_number: None,
            format: "mp3".into(),
            sample_rate: Some(44100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 1000,
            file_size: size,
            mtime_ms: mtime,
            genres: vec![],
            rg_track_gain_db: None,
            rg_album_gain_db: None,
            rg_track_peak: None,
            rg_album_peak: None,
        };
        db::upsert_track(&conn, &rec, None, None).unwrap();

        // Бэкфилл ReplayGain уже завершён, иначе файл без RG-тегов
        // перепарсился бы и не попал в unchanged.
        db::set_setting(&conn, "rg_backfill_done", "1").unwrap();

        let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let progress_clone = progress.clone();
        let result = scan_folder(&mut conn, &dir, true, None, &move |p, t| {
            progress_clone.lock().unwrap().push((p, t));
        })
        .unwrap();

        assert_eq!(result.total, 1, "должен быть найден один файл");
        assert_eq!(
            result.unchanged, 1,
            "файл должен быть отмечен как неизменённый"
        );

        let events = progress.lock().unwrap();
        assert!(
            !events.is_empty(),
            "должно быть хотя бы одно событие прогресса"
        );
        let last = events.last().unwrap();
        assert_eq!(
            *last,
            (1, 1),
            "финальное событие должно достигать (processed, total)"
        );

        let _ = fs::remove_dir_all(&dir);

    }
    fn write_tagged_mp3(path: &Path, lyrics_text: Option<&str>, with_cover: bool) {
        use lofty::config::WriteOptions;
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{ItemKey, Tag, TagExt, TagType};
        write_minimal_mp3(path);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Track".to_string());
        tag.set_album("Album".to_string());
        if let Some(text) = lyrics_text {
            tag.insert_text(ItemKey::UnsyncLyrics, text.to_string());
        }
        if with_cover {
            let picture = Picture::unchecked(vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0xFF, 0xD9])
                .mime_type(MimeType::Jpeg)
                .pic_type(PictureType::CoverFront)
                .build();
            tag.push_picture(picture);
        }
        tag.save_to_path(path, WriteOptions::new()).unwrap();
    }

    /// MP3 с раздельными тегами исполнителя трека и исполнителя альбома —
    /// для тестов группировки альбомов.
    fn write_grouped_mp3(
        path: &Path,
        title: &str,
        artist: Option<&str>,
        album_artist: Option<&str>,
        album: Option<&str>,
    ) {
        use lofty::config::WriteOptions;
        use lofty::tag::{ItemKey, Tag, TagExt, TagType};
        write_minimal_mp3(path);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title(title.to_string());
        if let Some(a) = artist {
            tag.set_artist(a.to_string());
        }
        if let Some(a) = album_artist {
            tag.insert_text(ItemKey::AlbumArtist, a.to_string());
        }
        if let Some(a) = album {
            tag.set_album(a.to_string());
        }
        tag.save_to_path(path, WriteOptions::new()).unwrap();
    }

    #[test]
    fn scan_folder_extracts_folder_cover() {
        let dir = temp_dir("cover");
        let path = dir.join("track.mp3");
        write_tagged_mp3(&path, None, false);
        fs::write(dir.join("cover.jpg"), b"jpg-cover-data").unwrap();

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        let covers_dir = dir.join("covers");
        let result = scan_folder(&mut conn, &dir, true, Some(&covers_dir), &|_, _| {}).unwrap();
        assert_eq!(result.added, 1, "track must be added");

        let cover_path: Option<String> = conn
            .query_row("SELECT cover_path FROM albums LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(cover_path.is_some(), "album must have a cover path");
        let cover_path = cover_path.unwrap();
        assert!(std::path::Path::new(&cover_path).exists());
        assert!(std::path::Path::new(&cover_path).starts_with(&covers_dir));
        assert!(dir.join("cover.jpg").exists(), "original folder cover must remain");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_groups_albums_by_album_artist() {
        let dir = temp_dir("albumartist");
        let a = dir.join("01.mp3");
        let b = dir.join("02.mp3");
        // Трек с другим исполнителем (feat) и трек самого артиста альбома.
        write_grouped_mp3(&a, "Feat Track", Some("Guest A"), Some("Main Artist"), Some("Album"));
        write_grouped_mp3(&b, "Main Track", Some("Main Artist"), Some("Main Artist"), Some("Album"));

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.added, 2);

        let album_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(album_count, 1, "один Album Artist — один альбом");

        let artist_name: String = conn
            .query_row(
                "SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(artist_name, "Main Artist", "альбом привязан к Album Artist");

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].album_id, items[1].album_id, "оба трека в одном альбоме");
        assert!(
            items.iter().any(|t| t.artist_name == "Guest A"),
            "исполнитель трека (feat) сохраняется в денормализации"
        );
        assert_eq!(
            items[0].album_artist_name.as_deref(),
            Some("Main Artist"),
            "TrackItem отдаёт исполнителя альбома"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_splits_combined_album_artist_tag() {
        let dir = temp_dir("combinedalbumartist");
        let a = dir.join("01.mp3");
        // Теггеры часто пишут в ALBUMARTIST весь склеенный список участников.
        write_grouped_mp3(
            &a,
            "4D",
            Some("Bad Computer, Ryan Coss"),
            Some("Bad Computer, Ryan Coss"),
            Some("4D"),
        );

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();

        let artist_name: String = conn
            .query_row(
                "SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            artist_name, "Bad Computer",
            "альбом привязан к основному имени из TPE2"
        );

        // Ни склеенный артист, ни лишние сущности в БД не остаются.
        let combined: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM artists WHERE name LIKE '%,%')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!combined, "склеенный артист не должен создаваться");

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(
            items[0].artists,
            vec!["Bad Computer".to_string(), "Ryan Coss".to_string()]
        );
        // Полный список исполнителей альбома сохранён в albums.album_artists
        // (порядок тега ALBUMARTIST) — для отображения совместного альбома.
        assert_eq!(
            items[0].album_artists,
            vec!["Bad Computer".to_string(), "Ryan Coss".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_falls_back_to_first_artist_in_folder() {
        let dir = temp_dir("albumfallback");
        let a = dir.join("01.mp3");
        let b = dir.join("02.mp3");
        // Без тега Album Artist: группа определяется первым исполнителем
        // трека по отсортированному пути (01.mp3 раньше 02.mp3).
        write_grouped_mp3(&a, "Track One", Some("Artist B"), None, Some("Shared Album"));
        write_grouped_mp3(&b, "Track Two", Some("Artist A"), None, Some("Shared Album"));

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.added, 2);

        let (album_count, artist_name): (i64, String) = conn
            .query_row(
                "SELECT COUNT(*), (SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id LIMIT 1) FROM albums",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(album_count, 1, "фолбэк по папке собирает один альбом");
        assert_eq!(artist_name, "Artist B", "первый исполнитель по отсортированному пути");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_groups_by_majority_album_artist() {
        let dir = temp_dir("albummajority");
        let a = dir.join("01.mp3");
        let b = dir.join("02.mp3");
        let c = dir.join("03.mp3");
        // Два голоса за TPE2 "AJR" против одного за дроблёную строку
        // "AJR, Blue Man Group": альбом должен остаться ОДНИМ, исполнителем
        // альбома — большинство (раньше каждая строка TPE2 дробила альбом).
        write_grouped_mp3(&a, "Track One", Some("AJR"), Some("AJR"), Some("Neotheater"));
        write_grouped_mp3(&b, "Track Two", Some("AJR"), Some("AJR"), Some("Neotheater"));
        write_grouped_mp3(
            &c,
            "Track Three",
            Some("AJR"),
            Some("AJR, Blue Man Group"),
            Some("Neotheater"),
        );

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.added, 3);

        let album_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(album_count, 1, "мажоритарный TPE2 склеивает альбом");

        let artist_name: String = conn
            .query_row(
                "SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(artist_name, "AJR", "альбом привязан к большинству TPE2");

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 3);
        assert!(
            items.iter().all(|t| t.album_id == items[0].album_id),
            "все три трека в одном альбоме"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_removes_albums_with_only_unavailable_tracks() {
        let dir = temp_dir("deadalbum");
        let path = dir.join("01.mp3");
        write_grouped_mp3(&path, "Track", Some("Real Artist"), None, Some("Live Album"));

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        // Фантом: недоступный трек мёртвого альбома (симуляция исчезнувшей
        // папки из старой БД). Его строка удерживала карточку альбома.
        let dead_artist_id = db::get_or_create_artist(&conn, "Dead Artist").unwrap().unwrap();
        let dead_album_id = db::get_or_create_album(&conn, "Dead Album", Some(dead_artist_id), None)
            .unwrap()
            .unwrap();
        conn.execute(
            "INSERT INTO tracks (path, title, artist_id, album_id, format, duration_ms,
                                 added_at, artist_name, album_title, available,
                                 mtime_ms, file_size)
             VALUES ('Z:/точно/нет/такого/файла.mp3', 'Phantom', ?1, ?2, 'mp3', 1,
                     strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'Dead Artist', 'Dead Album', 0,
                     0, 0)",
            rusqlite::params![dead_artist_id, dead_album_id],
        )
        .unwrap();
        let albums_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(albums_before, 1, "мёртвый альбом присутствует до скана");
        let dead_title: String = conn
            .query_row("SELECT title FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dead_title, "Dead Album");

        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.added, 1);

        let album_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(album_count, 1, "альбом без доступных треков удалён");
        let remaining: String = conn
            .query_row("SELECT title FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, "Live Album");
        let phantom: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tracks WHERE available = 0 AND title = 'Phantom'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(phantom, 1, "строка недоступного трека сохраняется (отложенное удаление; album_title денорм очищается триггером после ON DELETE SET NULL)");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_regroups_fragmented_albums_and_cleans_orphans() {
        let dir = temp_dir("regroup");
        let a = dir.join("01.mp3");
        let b = dir.join("02.mp3");
        write_grouped_mp3(&a, "Track One", Some("Guest A"), Some("Album Host"), Some("Split Album"));
        write_grouped_mp3(&b, "Track Two", Some("Host Artist"), Some("Album Host"), Some("Split Album"));

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        // Симуляция старой БД: дроблёные альбомы — по строке на исполнителя трека.
        // mtime/size совпадают с файлами — обычный скан сочтёт их неизменёнными
        // и НЕ будет перепарсивать; перегруппировать должна миграция.
        for (path, artist_name) in [(&a, "Guest A"), (&b, "Host Artist")] {
            let rec = TrackRecord {
                path: path.to_string_lossy().to_string(),
                title: "T".into(),
                artist: Some(artist_name.into()),
                artists: Vec::new(),
                album_artist: None,
                album: Some("Split Album".into()),
                year: None,
                disc_number: None,
                track_number: None,
                format: "mp3".into(),
                sample_rate: None,
                bit_depth: None,
                channels: None,
                duration_ms: 1000,
                file_size: fs::metadata(path).unwrap().len() as i64,
                mtime_ms: mtime_ms(path).unwrap_or(0),
                genres: vec![],
                rg_track_gain_db: None,
                rg_album_gain_db: None,
                rg_track_peak: None,
                rg_album_peak: None,
            };
            let artist_id = db::get_or_create_artist(&conn, artist_name).unwrap().unwrap();
            let album_id = db::get_or_create_album(&conn, "Split Album", Some(artist_id), None)
                .unwrap()
                .unwrap();
            db::upsert_track(&conn, &rec, Some(artist_id), Some(album_id)).unwrap();
        }
        let fragmented_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fragmented_before, 2, "подготовлены дроблёные строки");

        let result = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(result.total, 2);

        let album_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap();
        assert_eq!(album_count, 1, "дробление устранено миграцией");

        let artist_name: String = conn
            .query_row(
                "SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(artist_name, "Album Host", "регруппировка по тегу Album Artist");

        let items = db::list_tracks(&conn, 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].album_id, items[1].album_id);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_extracts_embedded_cover() {
        let dir = temp_dir("apic");
        let path = dir.join("track.mp3");
        write_tagged_mp3(&path, None, true);

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        let covers_dir = dir.join("covers");
        let result = scan_folder(&mut conn, &dir, true, Some(&covers_dir), &|_, _| {}).unwrap();
        assert_eq!(result.added, 1);

        let cover_path: Option<String> = conn
            .query_row("SELECT cover_path FROM albums LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let cover_path = cover_path.expect("embedded cover must be extracted");
        assert!(std::path::Path::new(&cover_path).exists());
        assert!(std::path::Path::new(&cover_path).starts_with(&covers_dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_backfills_cover_for_unchanged_files() {
        let dir = temp_dir("backfill");
        let path = dir.join("track.mp3");
        write_tagged_mp3(&path, None, true);

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        let first = scan_folder(&mut conn, &dir, true, None, &|_, _| {}).unwrap();
        assert_eq!(first.added, 1);

        let cover_before: Option<String> = conn
            .query_row("SELECT cover_path FROM albums LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(cover_before.is_none());

        let covers_dir = dir.join("covers");
        let second = scan_folder(&mut conn, &dir, true, Some(&covers_dir), &|_, _| {}).unwrap();
        assert_eq!(second.unchanged, 1);

        let cover_path: Option<String> = conn
            .query_row("SELECT cover_path FROM albums LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let cover_path = cover_path.expect("cover should be backfilled");
        assert!(std::path::Path::new(&cover_path).exists());
        assert!(std::path::Path::new(&cover_path).starts_with(&covers_dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_does_not_overwrite_existing_cover_cache() {
        let dir = temp_dir("no-overwrite");
        let path = dir.join("track.mp3");
        write_tagged_mp3(&path, None, true);

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();

        let covers_dir = dir.join("covers");
        let first = scan_folder(&mut conn, &dir, true, Some(&covers_dir), &|_, _| {}).unwrap();
        assert_eq!(first.added, 1);

        let cover_path: Option<String> = conn
            .query_row("SELECT cover_path FROM albums LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let cover_path = cover_path.unwrap();
        let meta1 = std::fs::metadata(&cover_path).unwrap();
        let modified1 = meta1.modified().unwrap();

        let second = scan_folder(&mut conn, &dir, true, Some(&covers_dir), &|_, _| {}).unwrap();
        assert_eq!(second.unchanged, 1);

        let meta2 = std::fs::metadata(&cover_path).unwrap();
        let modified2 = meta2.modified().unwrap();
        assert_eq!(modified1, modified2, "cache must not be overwritten");
        let _ = fs::remove_dir_all(&dir);
    }
}








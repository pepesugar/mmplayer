//! Слой доступа к БД фонотеки (SQLite + FTS5).
//!
//! Отвечает за:
//! * открытие/инициализацию БД из [`SCHEMA_SQL`] (`db/schema.sql`);
//! * CRUD папок фонотеки (для меню настроек и watcher'а);
//! * вставку/обновление треков при индексировании (контракт денормализации:
//!   `artist_name` / `album_title` передаются в самом INSERT — см. docs/schema.md);
//! * выборку и полнотекстовый поиск треков для страницы фонотеки.

pub mod mixes;

pub mod schema {
    /// Полный инициализирующий SQL-скрипт (идемпотентный).
    pub const SQL: &str = include_str!("schema.sql");
}

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

use crate::indexer::artist_split::{split_artist_names, SplitOptions};

/// Открыть (или создать) БД по указанному пути и применить схему.
pub fn open_at(db_path: &Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open(db_path)?;
    configure_connection(&conn)?;
    init(&conn)?;
    Ok(conn)
}

/// Прагмы соединения поверх схемы (schema.sql не меняется — это уровень
/// соединения, а не схемы):
/// * `journal_mode=WAL` — читатели не блокируются писателем (сканирование
///   и поток-писатель play_events работают параллельно с выборками фронтенда);
/// * `busy_timeout=5000` — при конфликте блокировок ждать снятия до 5 с
///   вместо мгновенной ошибки `SQLITE_BUSY`.
pub fn configure_connection(conn: &Connection) -> Result<(), rusqlite::Error> {
    // journal_mode возвращает строку-результат, поэтому не execute_batch,
    // а явный запрос с чтением значения (заодно фиксирует применённый режим).
    conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0))?;
    conn.busy_timeout(Duration::from_millis(5000))
}

/// Применить схему к соединению (идемпотентно).
pub fn init(conn: &Connection) -> Result<(), rusqlite::Error> {
    // Внешний FTS5-контент требует, чтобы ВСЕ каскадные обновления
    // (триггер внутри триггера) тоже срабатывали, иначе FTS-индекс
    // рассинхронизируется с таблицей tracks.
    conn.pragma_update(None, "recursive_triggers", true)?;
    conn.execute_batch(schema::SQL)?;
    migrate_v2(conn)?;
    migrate_v3(conn)?;
    migrate_v4(conn)?;
    migrate_v5(conn)?;
    migrate_v7(conn)?;
    migrate_v8(conn)?;
    Ok(())
}

/// Миграция до схемы v2: колонка `playlists.system_key`, таблица `favorite_albums`
/// и гарантированное наличие заготовленного плейлиста «Избранное».
fn migrate_v2(conn: &Connection) -> Result<(), rusqlite::Error> {
    let has_system_key = {
        let mut stmt = conn.prepare("PRAGMA table_info(playlists)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        cols.iter().any(|c| c == "system_key")
    };
    if !has_system_key {
        conn.execute("ALTER TABLE playlists ADD COLUMN system_key TEXT", [])?;
        conn.execute(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_playlists_system_key
             ON playlists(system_key) WHERE system_key IS NOT NULL",
            [],
        )?;
    }
    ensure_favorites_playlist(conn)?;
    conn.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    Ok(())
}

/// Ключ settings с пользовательским списком исключений разделения артистов
/// (JSON-массив строк; расширяет встроенный список `BUILTIN_EXCEPTIONS`).
pub const ARTIST_SPLIT_EXCEPTIONS_KEY: &str = "artist_split_exceptions";

/// Прочитать пользовательские исключения разделения артистов из `settings`.
pub fn read_artist_split_exceptions(conn: &Connection) -> Vec<String> {
    match get_setting(conn, ARTIST_SPLIT_EXCEPTIONS_KEY) {
        Ok(Some(json)) => serde_json::from_str::<Vec<String>>(&json).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Сохранить пользовательские исключения разделения артистов в `settings`.
pub fn write_artist_split_exceptions(
    conn: &Connection,
    exceptions: &[String],
) -> Result<(), rusqlite::Error> {
    let json = serde_json::to_string(exceptions)
        .unwrap_or_else(|_| "[]".to_string());
    set_setting(conn, ARTIST_SPLIT_EXCEPTIONS_KEY, &json)
}

/// Миграция до схемы v3: разбиение «склеенных» исполнителей из тегов.
///
/// До v3 совместные треки («A, B») создавали одного артиста «A, B». Миграция:
/// * разбивает `tracks.artist_name` на отдельных артистов (та же логика, что
///   и при сканировании: встроенные + пользовательские исключения, защита
///   по известным исполнителям альбомов);
/// * заполняет junction `track_artists` (position — порядок в строке тега);
/// * ставит `tracks.artist_id` первому (основному) артисту;
/// * удаляет осиротевшие «склеенные» записи артистов (без треков и альбомов).
///
/// Идемпотентна: повторный вызов пропускается по `schema_version`. Пересканирование
/// фонотеки не требуется — исходные строки уже сохранены в `artist_name`.
fn migrate_v3(conn: &Connection) -> Result<(), rusqlite::Error> {
    let applied: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_version WHERE version = 3)",
        [],
        |r| r.get(0),
    )?;
    if applied {
        return Ok(());
    }

    let tx = conn.unchecked_transaction()?;

    // --- 1. «Склеенные» исполнители альбомов ---
    // У альбома (albums.artist_id) оставляем ОДНОГО (основного) артиста —
    // первый из разделения строки; остальные участники достаются альбому
    // через связи треков. Защита здесь — только встроенные и пользовательские
    // исключения (само имя альбомного артиста не защищает себя от разбиения).
    let exceptions = read_artist_split_exceptions(&tx);
    let opts_albums = SplitOptions::new(&exceptions, &[]);
    let albums: Vec<(i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT a.id, ar.name FROM albums a
             JOIN artists ar ON ar.id = a.artist_id
             WHERE ar.name <> ''",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    for (album_id, name) in albums {
        let names = split_artist_names(&name, &opts_albums);
        if let Some(first) = names.first() {
            if let Some(primary_id) = get_or_create_artist(&tx, first)? {
                tx.execute(
                    "UPDATE albums SET artist_id = ?1 WHERE id = ?2",
                    rusqlite::params![primary_id, album_id],
                )?;
            }
        }
    }

    // --- 2. Треки: junction + основной исполнитель ---
    // Защищённые префиксы: актуальные исполнители альбомов (после шага 1) —
    // начало строки тега, совпадающее с ними, не разбивается.
    let mut protected: Vec<String> = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT DISTINCT aa.name FROM albums a
             JOIN artists aa ON aa.id = a.artist_id
             WHERE aa.name IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows {
            protected.push(row?);
        }
    }

    let opts = SplitOptions::new(&exceptions, &protected);

    let tracks: Vec<(i64, String, Option<i64>)> = {
        let mut stmt = tx.prepare(
            "SELECT id, artist_name, artist_id FROM tracks WHERE artist_name <> ''",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    for (track_id, artist_name, _) in tracks {
        let names =
            crate::indexer::artist_split::split_artist_names(&artist_name, &opts);
        if names.is_empty() {
            continue;
        }
        let mut artist_ids: Vec<i64> = Vec::with_capacity(names.len());
        for name in &names {
            if let Some(id) = get_or_create_artist(&tx, name)? {
                artist_ids.push(id);
            }
        }
        if artist_ids.is_empty() {
            continue;
        }
        tx.execute("DELETE FROM track_artists WHERE track_id = ?1", [track_id])?;
        for (position, artist_id) in artist_ids.iter().enumerate() {
            tx.execute(
                "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![track_id, artist_id, position as i64],
            )?;
        }
        // Основной исполнитель трека — первый из разбора строки тега.
        tx.execute(
            "UPDATE tracks SET artist_id = ?1 WHERE id = ?2",
            rusqlite::params![artist_ids[0], track_id],
        )?;
    }

    // Осиротевшие «склеенные» артисты: без треков, альбомов и junction-связей.
    tx.execute(
        "DELETE FROM artists WHERE NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM albums WHERE albums.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM track_artists WHERE track_artists.artist_id = artists.id)",
        [],
    )?;

    tx.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Миграция до схемы v4: список всех исполнителей альбома.
///
/// Добавляется колонка `albums.album_artists` (JSON-массив имён в порядке тега
/// ALBUMARTIST). Точное значение записывает сканер при пересканировании; для
/// уже существующих альбомов делается best-effort заполнение — упорядоченный
/// union исполнителей треков альбома по junction `track_artists` (тот же
/// порядок, что и при чтении).
///
/// Условие запуска — ОТСУТСТВИЕ колонки (а не строка в `schema_version`):
/// `schema.sql` выполняется раньше миграций и уже проставляет отметку v4, поэтому
/// проверка по версии пропустила бы обновление реальной старой БД. Идемпотентность
/// обеспечивается самой проверкой колонки.
fn migrate_v4(conn: &Connection) -> Result<(), rusqlite::Error> {
    use std::collections::HashMap;
    let has_album_artists = {
        let mut stmt = conn.prepare("PRAGMA table_info(albums)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        cols.iter().any(|c| c == "album_artists")
    };
    if has_album_artists {
        // Свежая схема (или миграция уже применена): заполнение не требуется.
        return Ok(());
    }

    conn.execute("ALTER TABLE albums ADD COLUMN album_artists TEXT", [])?;

    let tx = conn.unchecked_transaction()?;

    // Best-effort заполнение: union исполнителей треков альбома
    // (порядок треков: disc/track номер, затем id; внутри трека — position).
    let albums: Vec<(i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT t.album_id, t.id FROM tracks t
             JOIN albums a ON a.id = t.album_id
             WHERE t.album_id IS NOT NULL
             ORDER BY t.album_id, t.disc_number, t.track_number, t.id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut by_album: HashMap<i64, Vec<i64>> = HashMap::new();
    for (album_id, track_id) in albums {
        by_album.entry(album_id).or_default().push(track_id);
    }
    for (album_id, track_ids) in by_album {
        let names = album_track_artist_names(&tx, &track_ids)?;
        if names.is_empty() {
            continue;
        }
        let json = serde_json::to_string(&names).unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "UPDATE albums SET album_artists = ?1 WHERE id = ?2",
            rusqlite::params![json, album_id],
        )?;
    }

    tx.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Миграция до схемы v5: колонка `playlists.cover_path` — пользовательская
/// обложка плейлиста (путь к копии изображения в каталоге covers).
///
/// Условие запуска — ОТСУТСТВИЕ колонки (а не строка в `schema_version`):
/// `schema.sql` выполняется раньше миграций и уже проставляет отметку v5
/// (см. комментарий migrate_v4). Идемпотентность обеспечивается проверкой колонки.
fn migrate_v5(conn: &Connection) -> Result<(), rusqlite::Error> {
    let has_cover_path = {
        let mut stmt = conn.prepare("PRAGMA table_info(playlists)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        cols.iter().any(|c| c == "cover_path")
    };
    if has_cover_path {
        return Ok(());
    }
    conn.execute("ALTER TABLE playlists ADD COLUMN cover_path TEXT", [])?;
    conn.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (5, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    Ok(())
}

/// Миграция до схемы v7: ReplayGain-теги треков.
///
/// Добавляются колонки `tracks.rg_track_gain_db` / `rg_album_gain_db` /
/// `rg_track_peak` / `rg_album_peak` (REAL NULL). Значения записывает сканер
/// при пересканировании; для существующих треков они остаются NULL до
/// пересканирования. Условие запуска — отсутствие любой из колонок
/// (аналогично migrate_v4/migrate_v5: `schema.sql` проставляет отметку v7
/// раньше миграций, поэтому проверка по версии пропустила бы старую БД).
fn migrate_v7(conn: &Connection) -> Result<(), rusqlite::Error> {
    let has_rg_columns = {
        let mut stmt = conn.prepare("PRAGMA table_info(tracks)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        cols.iter().any(|c| c == "rg_track_gain_db")
    };
    if has_rg_columns {
        return Ok(());
    }
    for column in [
        "rg_track_gain_db",
        "rg_album_gain_db",
        "rg_track_peak",
        "rg_album_peak",
    ] {
        conn.execute(
            &format!("ALTER TABLE tracks ADD COLUMN {column} REAL"),
            [],
        )?;
    }
    conn.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (7, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    // Бэкфилл ReplayGain: сбрасываем флаг, чтобы первый после апгрейда скан
    // перепарсил файлы с пустыми RG-колонками (см. scan_folder).
    conn.execute(
        "DELETE FROM settings WHERE key = 'rg_backfill_done'",
        [],
    )?;
    Ok(())
}

/// Миграция до схемы v8: колонка `playlists.description` — пользовательское
/// описание плейлиста (пустая строка по умолчанию).
///
/// Условие запуска — ОТСУТСТВИЕ колонки (аналогично migrate_v5/migrate_v7:
/// `schema.sql` проставляет отметку v8 раньше миграций).
fn migrate_v8(conn: &Connection) -> Result<(), rusqlite::Error> {
    let has_description = {
        let mut stmt = conn.prepare("PRAGMA table_info(playlists)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        cols.iter().any(|c| c == "description")
    };
    if has_description {
        return Ok(());
    }
    conn.execute(
        "ALTER TABLE playlists ADD COLUMN description TEXT NOT NULL DEFAULT ''",
        [],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO schema_version(version, applied_at)
         VALUES (8, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        [],
    )?;
    Ok(())
}

/// Упорядоченный union исполнителей перечисленных треков по junction
/// `track_artists` (порядок треков как в переданном списке, внутри — position).
fn album_track_artist_names(
    conn: &Connection,
    track_ids: &[i64],
) -> Result<Vec<String>, rusqlite::Error> {
    use std::collections::HashMap;
    if track_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = track_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT ta.track_id, ar.name FROM track_artists ta
         JOIN artists ar ON ar.id = ta.artist_id
         WHERE ta.track_id IN ({placeholders})
         ORDER BY ta.position"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(track_ids.iter()), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut by_track: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let (track_id, name) = row?;
        by_track.entry(track_id).or_default().push(name);
    }
    let mut names: Vec<String> = Vec::new();
    for track_id in track_ids {
        for name in by_track.get(track_id).into_iter().flatten() {
            if !names.iter().any(|existing| existing == name) {
                names.push(name.clone());
            }
        }
    }
    Ok(names)
}

// ---------------------------------------------------------------------------
// Папки фонотеки
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub path: String,
    pub recursive: bool,
    pub added_at: String,
    pub last_scan_at: Option<String>,
}

/// Добавить папку фонотеки. Путь должен существовать и быть каталогом.
pub fn add_folder(conn: &Connection, path: &str, recursive: bool) -> Result<Folder, DbError> {
    if !Path::new(path).is_dir() {
        return Err(DbError::InvalidFolder(format!(
            "Путь не существует или не является каталогом: {path}"
        )));
    }
    conn.execute(
        "INSERT INTO folders (path, recursive, added_at)
         VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        rusqlite::params![path, recursive as i64],
    )
    .map_err(DbError::Sql)?;
    get_folder(conn, conn.last_insert_rowid())
}

pub fn get_folder(conn: &Connection, id: i64) -> Result<Folder, DbError> {
    conn.query_row(
        "SELECT id, path, recursive, added_at, last_scan_at FROM folders WHERE id = ?1",
        [id],
        |row| folder_from_row(row),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => DbError::NotFound(format!("Папка #{id} не найдена")),
        other => DbError::Sql(other),
    })
}

fn folder_from_row(row: &rusqlite::Row<'_>) -> Result<Folder, rusqlite::Error> {
    Ok(Folder {
        id: row.get(0)?,
        path: row.get(1)?,
        recursive: row.get::<_, i64>(2)? != 0,
        added_at: row.get(3)?,
        last_scan_at: row.get(4)?,
    })
}

pub fn list_folders(conn: &Connection) -> Result<Vec<Folder>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT id, path, recursive, added_at, last_scan_at FROM folders ORDER BY id",
    )?;
    let rows = stmt.query_map([], folder_from_row)?;
    rows.collect()
}

/// Отметить время последнего сканирования папки.
pub fn set_folder_last_scan(conn: &Connection, id: i64) -> Result<(), rusqlite::Error> {
    conn.execute(
        "UPDATE folders SET last_scan_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// Экранировать литерал для LIKE с `ESCAPE '\'` (обратный слэш — escape-символ,
/// поэтому в путях Windows его надо удваивать в первую очередь).
fn escape_like_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Удалить папку из списка фонотеки и вычистить её индекс: все треки, пути
/// которых лежат внутри папки (включая недоступные), удаляются, а осиротевшие
/// альбомы (без доступных треков) и исполнители (без треков, альбомов и связей
/// track_artists) подчищаются — та же семантика, что и при сканировании.
/// Плейлисты остаются, но ссылки на удалённые треки уходят по CASCADE.
/// Возвращает пути кэшированных обложек удалённых альбомов, на которые после
/// удаления не ссылается ни один оставшийся альбом (файлы, общие с другими
/// альбомами, не возвращаются — их не нужно удалять; БД не занимается
/// файловой системой).
pub fn remove_folder(conn: &Connection, id: i64) -> Result<Vec<String>, rusqlite::Error> {
    let path: String = conn.query_row(
        "SELECT path FROM folders WHERE id = ?1",
        [id],
        |row| row.get(0),
    )?;

    let tx = conn.unchecked_transaction()?;

    // Префикс «папка + разделитель»: треки самой папки (path == folder.path)
    // не встречаются (это директория), но LIKE покрывает и вложенные уровни.
    let base = path.trim_end_matches(['\\', '/']);
    let pattern = format!("{}\\\\%", escape_like_literal(base));

    tx.execute(
        "DELETE FROM tracks WHERE path LIKE ?1 ESCAPE '\\'",
        [&pattern],
    )?;

    // Обложки альбомов, которые сейчас исчезнут (используем их ниже при удалении).
    let mut stmt = tx.prepare(
        "SELECT cover_path FROM albums
         WHERE cover_path IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.album_id = albums.id AND tracks.available = 1)",
    )?;
    let mut cover_paths = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    tx.execute(
        "DELETE FROM albums WHERE NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.album_id = albums.id AND tracks.available = 1)",
        [],
    )?;
    tx.execute(
        "DELETE FROM artists WHERE NOT EXISTS (
             SELECT 1 FROM tracks WHERE tracks.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM albums WHERE albums.artist_id = artists.id)
         AND NOT EXISTS (
             SELECT 1 FROM track_artists WHERE track_artists.artist_id = artists.id)",
        [],
    )?;

    tx.execute("DELETE FROM folders WHERE id = ?1", [id])?;

    // Файлы кэша обложек именуются по хешу содержимого и могут разделяться
    // несколькими альбомами (в том числе из других папок). Отдаём наверх
    // только те пути, на которые после удаления больше не ссылается ни один
    // альбом, — иначе удаление файла сломало бы обложку чужого альбома.
    let referenced: Vec<(String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT cover_path, COUNT(*) FROM albums WHERE cover_path IS NOT NULL GROUP BY cover_path",
        )?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?
    };
    let still_used: std::collections::HashSet<String> = referenced
        .into_iter()
        .filter_map(|(p, count)| if count > 0 { Some(p) } else { None })
        .collect();
    cover_paths.retain(|p| !still_used.contains(p));

    tx.commit()?;
    Ok(cover_paths)
}

/// Полный сброс фонотеки: удаляет все треки, альбомы, исполнителей, жанры,
/// избранные альбомы, папки, состояние плеера и снимки миксов. FTS-индекс
/// чистится триггерами tracks_fts_delete. Сознательно сохраняются:
/// * плейлисты (в том числе «Избранное») — остаются пустыми оболочками;
/// * настройки (settings) и EQ-пресеты (eq_presets).
/// Возвращает пути кэшированных обложек удалённых альбомов (файлы удаляет
/// вызывающая сторона).
pub fn reset_library(conn: &Connection) -> Result<Vec<String>, rusqlite::Error> {
    // Пути обложек собираем ДО удаления альбомов.
    let mut stmt = conn.prepare(
        "SELECT cover_path FROM albums WHERE cover_path IS NOT NULL",
    )?;
    let cover_paths = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let tx = conn.unchecked_transaction()?;
    // Сначала треки: CASCADE уносит track_artists, track_genres, lyrics,
    // playlist_tracks и play_events.
    tx.execute("DELETE FROM tracks", [])?;
    tx.execute("DELETE FROM favorite_albums", [])?;
    tx.execute("DELETE FROM albums", [])?;
    tx.execute("DELETE FROM artists", [])?;
    tx.execute("DELETE FROM genres", [])?;
    tx.execute("DELETE FROM folders", [])?;
    tx.execute("DELETE FROM playback_state", [])?;
    tx.execute("DELETE FROM mix_snapshots", [])?;
    tx.commit()?;
    Ok(cover_paths)
}

/// Пометить недоступными треки, чьи файлы исчезли с диска (запуск при старте
/// приложения, до первого скана папок). Возвращает количество помеченных.
pub fn mark_missing_tracks(conn: &Connection) -> Result<usize, rusqlite::Error> {
    // Сначала собираем ids с закрытием курсора: UPDATE по той же таблице
    // при открытом SELECT не гарантируется SQLite.
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT id, path FROM tracks WHERE available = 1")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.filter_map(|row| {
            let (id, path) = row.ok()?;
            if std::path::Path::new(&path).exists() {
                None
            } else {
                Some(id)
            }
        })
        .collect()
    };
    let mut marked = 0;
    for id in &ids {
        marked += conn.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [id])?;
    }
    Ok(marked)
}

// ---------------------------------------------------------------------------
// Справочники: исполнители / альбомы / жанры
// ---------------------------------------------------------------------------

/// Найти исполнителя по имени или создать нового. Возвращает id или `None`,
/// если имя пустое (трек без тегов исполнителя).
pub fn get_or_create_artist(conn: &Connection, name: &str) -> Result<Option<i64>, rusqlite::Error> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    conn.execute(
        "INSERT OR IGNORE INTO artists (name) VALUES (?1)",
        [name],
    )?;
    let id: i64 = conn.query_row("SELECT id FROM artists WHERE name = ?1", [name], |r| {
        r.get(0)
    })?;
    Ok(Some(id))
}

/// Найти альбом по (название, исполнитель) или создать новый.
pub fn get_or_create_album(
    conn: &Connection,
    title: &str,
    artist_id: Option<i64>,
    year: Option<i64>,
) -> Result<Option<i64>, rusqlite::Error> {
    let title = title.trim();
    if title.is_empty() {
        return Ok(None);
    }
    // Уникальность albums(title, artist_id): при поиске NULL artist_id
    // сравнение `artist_id IS ?` срабатывает и для NULL, и для конкретного id.
    conn.execute(
        "INSERT INTO albums (title, artist_id, year, created_at)
         SELECT ?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE NOT EXISTS (
             SELECT 1 FROM albums WHERE title = ?1 AND artist_id IS ?2
         )",
        rusqlite::params![title, artist_id, year],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM albums WHERE title = ?1 AND artist_id IS ?2",
        rusqlite::params![title, artist_id],
        |r| r.get(0),
    )?;
    Ok(Some(id))
}

/// Найти жанр по имени или создать новый. Возвращает все id по списку имён.
pub fn get_or_create_genres(
    conn: &Connection,
    names: &[String],
) -> Result<Vec<i64>, rusqlite::Error> {
    let mut ids: Vec<i64> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        // Дедупликация входа (регистронезависимо): один жанр — один id.
        let key = name.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        conn.execute("INSERT OR IGNORE INTO genres (name) VALUES (?1)", [name])?;
        let id: i64 = conn.query_row("SELECT id FROM genres WHERE name = ?1", [name], |r| {
            r.get(0)
        })?;
        ids.push(id);
    }
    Ok(ids)
}

// ---------------------------------------------------------------------------
// Треки
// ---------------------------------------------------------------------------

/// Метаданные одного аудиофайла, подготовленные индексатором к записи.
#[derive(Debug, Clone)]
pub struct TrackRecord {
    pub path: String,
    pub title: String,
    /// Исходная строка исполнителя из тега (для отображения, денормализация).
    pub artist: Option<String>,
    /// Отдельные артисты трека: нативные многозначные теги (TPE1 с несколькими
    /// значениями / \0-разделённые ID3v2) или уже разделённый список.
    /// Пустой список — разделить `artist` через [`track_artist_names`].
    pub artists: Vec<String>,
    /// Исполнитель альбома из тегов (TPE2 / ALBUMARTIST).
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<i64>,
    pub disc_number: Option<i64>,
    pub track_number: Option<i64>,
    pub format: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: i64,
    pub file_size: i64,
    pub mtime_ms: i64,
    pub genres: Vec<String>,
    /// ReplayGain из тегов (дБ / линейный peak); `None` — тега нет.
    /// Для R128-тегов (Q7.8) значение уже переведено в дБ.
    pub rg_track_gain_db: Option<f64>,
    pub rg_album_gain_db: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_peak: Option<f64>,
}

/// Список отдельных артистов трека по его записи: нативные многозначные теги,
/// если есть, иначе разделение строки тега (`artist`) с учётом пользовательских
/// исключений из `settings` и защиты по ALBUMARTIST трека.
pub fn track_artist_names(conn: &Connection, rec: &TrackRecord) -> Vec<String> {
    if !rec.artists.is_empty() {
        return rec.artists.clone();
    }
    let exceptions = read_artist_split_exceptions(conn);
    // Защищаем альбомного исполнителя только если он — ОДНО неделимое имя
    // (например «Tyler, The Creator»): запятые внутри такого префикса не режутся.
    // Если сам ALBUMARTIST разбивается на несколько имён — теггер записал в него
    // весь склеенный список участников (частый случай на коллаборациях),
    // и защищать нечего: строку исполнителя трека делим обычным образом.
    let opts_probe = SplitOptions::new(&exceptions, &[]);
    let protected: Vec<String> = rec
        .album_artist
        .as_deref()
        .map(str::trim)
        .filter(|aa| !aa.is_empty() && split_artist_names(aa, &opts_probe).len() <= 1)
        .map(|aa| aa.to_string())
        .into_iter()
        .collect();
    let opts = SplitOptions::new(&exceptions, &protected);
    split_artist_names(rec.artist.as_deref().unwrap_or(""), &opts)
}

/// Все исполнители альбома из «сырой» строки TPE2: строка делится как обычный
/// список (пользовательские и встроенные исключения применяются, защиты нет —
/// согласовано с миграцией v3).
pub fn album_artist_names(conn: &Connection, raw: &str) -> Vec<String> {
    let exceptions = read_artist_split_exceptions(conn);
    let opts = SplitOptions::new(&exceptions, &[]);
    split_artist_names(raw, &opts)
}

/// Сохранить список всех исполнителей альбома (JSON в `albums.album_artists`).
/// Пустой список записывается как NULL («не задано»).
pub fn update_album_artists(
    conn: &Connection,
    album_id: i64,
    names: &[String],
) -> Result<(), rusqlite::Error> {
    let json: Option<String> = if names.is_empty() {
        None
    } else {
        Some(serde_json::to_string(names).unwrap_or_else(|_| "[]".to_string()))
    };
    conn.execute(
        "UPDATE albums SET album_artists = ?1 WHERE id = ?2",
        rusqlite::params![json, album_id],
    )?;
    Ok(())
}

/// Вставить или обновить трек. Возвращает `(id, created)`:
/// `created == true`, если трек добавлен впервые.
///
/// Контракт денормализации (docs/schema.md): `artist_name` / `album_title`
/// передаются в самом INSERT, чтобы FTS-триггер получил согласованные данные.
///
/// Связи трек ↔ артисты (`track_artists`) записываются здесь же: основной
/// артист (`artist_id`) получает position 0, остальные — по порядку следования
/// в строке тега.
pub fn upsert_track(
    conn: &Connection,
    rec: &TrackRecord,
    artist_id: Option<i64>,
    album_id: Option<i64>,
) -> Result<(i64, bool), rusqlite::Error> {
    let artist_name = rec.artist.as_deref().unwrap_or("").trim().to_string();
    let album_title = rec.album.as_deref().unwrap_or("").trim().to_string();

    let existing: Option<i64> = conn
        .query_row("SELECT id FROM tracks WHERE path = ?1", [&rec.path], |r| r.get(0))
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;

    let id = if let Some(id) = existing {
        conn.execute(
            "UPDATE tracks SET
                title = ?2, album_id = ?3, artist_id = ?4, disc_number = ?5,
                track_number = ?6, year = ?7, format = ?8, sample_rate = ?9,
                bit_depth = ?10, channels = ?11, duration_ms = ?12,
                file_size = ?13, mtime_ms = ?14, available = 1,
                artist_name = ?15, album_title = ?16,
                rg_track_gain_db = ?17, rg_album_gain_db = ?18,
                rg_track_peak = ?19, rg_album_peak = ?20
             WHERE id = ?1",
            rusqlite::params![
                id,
                rec.title,
                album_id,
                artist_id,
                rec.disc_number,
                rec.track_number,
                rec.year,
                rec.format,
                rec.sample_rate,
                rec.bit_depth,
                rec.channels,
                rec.duration_ms,
                rec.file_size,
                rec.mtime_ms,
                artist_name,
                album_title,
                rec.rg_track_gain_db,
                rec.rg_album_gain_db,
                rec.rg_track_peak,
                rec.rg_album_peak,
            ],
        )?;
        id
    } else {
        conn.execute(
            "INSERT INTO tracks (
                path, title, album_id, artist_id, disc_number, track_number,
                year, format, sample_rate, bit_depth, channels, duration_ms,
                file_size, mtime_ms, added_at, artist_name, album_title,
                rg_track_gain_db, rg_album_gain_db, rg_track_peak, rg_album_peak
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?15, ?16,
                ?17, ?18, ?19, ?20
             )",
            rusqlite::params![
                rec.path,
                rec.title,
                album_id,
                artist_id,
                rec.disc_number,
                rec.track_number,
                rec.year,
                rec.format,
                rec.sample_rate,
                rec.bit_depth,
                rec.channels,
                rec.duration_ms,
                rec.file_size,
                rec.mtime_ms,
                artist_name,
                album_title,
                rec.rg_track_gain_db,
                rec.rg_album_gain_db,
                rec.rg_track_peak,
                rec.rg_album_peak,
            ],
        )?;
        conn.last_insert_rowid()
    };

    // Жанры: полная замена набора связей для трека.
    let genre_ids = get_or_create_genres(conn, &rec.genres)?;
    conn.execute("DELETE FROM track_genres WHERE track_id = ?1", [id])?;
    for gid in genre_ids {
        conn.execute(
            "INSERT OR IGNORE INTO track_genres (track_id, genre_id) VALUES (?1, ?2)",
            [id, gid],
        )?;
    }

    // Артисты трека: основной (artist_id, position 0) + остальные участники
    // из строки тега. Полная замена набора связей, как для жанров.
    let mut artist_ids: Vec<i64> = Vec::new();
    if let Some(pid) = artist_id {
        artist_ids.push(pid);
    }
    for name in track_artist_names(conn, rec) {
        if let Some(aid) = get_or_create_artist(conn, &name)? {
            if !artist_ids.contains(&aid) {
                artist_ids.push(aid);
            }
        }
    }
    conn.execute("DELETE FROM track_artists WHERE track_id = ?1", [id])?;
    for (position, aid) in artist_ids.iter().enumerate() {
        conn.execute(
            "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position)
             VALUES (?1, ?2, ?3)",
            rusqlite::params![id, aid, position as i64],
        )?;
    }

    Ok((id, existing.is_none()))
}

/// Строка трека для страницы фонотеки.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackItem {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist_name: String,
    /// Отдельные артисты трека по junction `track_artists` (position 0 = основной,
    /// совпадает с artist_name при отсутствии коллабораций).
    pub artists: Vec<String>,
    /// Все исполнители альбома трека — объединение артистов всех треков альбома
    /// по junction `track_artists` (порядок следования треков и позиций).
    /// Пусто, если у треков альбома нет junction-связей (старый бэкенд/моки).
    pub album_artists: Vec<String>,
    pub album_title: String,
    /// id альбома в БД (группировка альбомов, отличная от исполнителя трека).
    pub album_id: Option<i64>,
    /// Исполнитель альбома (из albums.artist_id), может отличаться от artist_name.
    pub album_artist_name: Option<String>,
    /// Жанры трека по junction `track_genres`/`genres` (названия без дублей);
    /// заполняется пакетно через attach_track_genres.
    pub genres: Vec<String>,
    pub format: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: i64,
    pub file_size: i64,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub year: Option<i64>,
    pub available: bool,
    pub cover_path: Option<String>,
    /// ReplayGain из тегов (дБ / линейный peak); `null`, если тегов нет.
    pub rg_track_gain_db: Option<f64>,
    pub rg_album_gain_db: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_peak: Option<f64>,
}

const TRACK_COLUMNS: &str = "t.id, t.path, t.title, t.artist_name, t.album_title, \
     t.format, t.duration_ms, t.file_size, t.track_number, t.disc_number, t.year, t.available, \
     a.cover_path, t.album_id, aa.name, t.sample_rate, t.bit_depth, t.channels, \
     a.album_artists, t.rg_track_gain_db, t.rg_album_gain_db, t.rg_track_peak, t.rg_album_peak";

/// Разобрать JSON-список исполнителей альбома (`albums.album_artists`).
/// NULL или некорректный JSON дают пустой список.
fn parse_album_artists(value: Option<String>) -> Vec<String> {
    match value {
        Some(json) if !json.is_empty() => serde_json::from_str::<Vec<String>>(&json)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !n.trim().is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn track_from_row(row: &rusqlite::Row<'_>) -> Result<TrackItem, rusqlite::Error> {
    Ok(TrackItem {
        id: row.get(0)?,
        path: row.get(1)?,
        title: row.get(2)?,
        artist_name: row.get(3)?,
        // Заполняется пакетно через attach_track_artists.
        artists: Vec::new(),
        album_title: row.get(4)?,
        format: row.get(5)?,
        duration_ms: row.get(6)?,
        file_size: row.get(7)?,
        track_number: row.get(8)?,
        disc_number: row.get(9)?,
        year: row.get(10)?,
        available: row.get::<_, i64>(11)? != 0,
        cover_path: row.get(12)?,
        album_id: row.get(13)?,
        album_artist_name: row.get(14)?,
        // Заполняется пакетно через attach_track_genres.
        genres: Vec::new(),
        sample_rate: row.get(15)?,
        bit_depth: row.get(16)?,
        channels: row.get(17)?,
        // Список исполнителей альбома (JSON albums.album_artists); при пустом
        // значении дозаполняется union-ом по junction в attach_track_artists.
        album_artists: parse_album_artists(row.get(18)?),
        rg_track_gain_db: row.get(19)?,
        rg_album_gain_db: row.get(20)?,
        rg_track_peak: row.get(21)?,
        rg_album_peak: row.get(22)?,
    })
}

/// Строка технических аудиосвойств трека из БД (для команды `get_track_audio_info`).
#[derive(Debug, Clone)]
pub struct TrackAudioRow {
    pub path: String,
    pub format: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    pub duration_ms: i64,
    pub file_size: Option<i64>,
}

/// Получить технические аудиосвойства трека из БД по его id.
pub fn get_track_audio_row(
    conn: &Connection,
    track_id: i64,
) -> Result<Option<TrackAudioRow>, rusqlite::Error> {
    match conn.query_row(
        "SELECT path, format, sample_rate, bit_depth, channels, duration_ms, file_size
         FROM tracks WHERE id = ?1",
        [track_id],
        |row| {
            Ok(TrackAudioRow {
                path: row.get(0)?,
                format: row.get(1)?,
                sample_rate: row.get(2)?,
                bit_depth: row.get(3)?,
                channels: row.get(4)?,
                duration_ms: row.get(5)?,
                file_size: row.get(6)?,
            })
        },
    ) {
        Ok(row) => Ok(Some(row)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Расширенные сведения о треке для экрана «Свойства трека»: метаданные БД,
/// статистика прослушиваний и сводка закэшированных текстов.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackDetailsRow {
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
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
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
    pub lyrics_source: Option<String>,
    pub lyrics_synced: bool,
    pub lyrics_offset_ms: i64,
    /// ReplayGain из тегов (дБ / линейный peak); `None` — тега нет.
    pub rg_track_gain_db: Option<f64>,
    pub rg_album_gain_db: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_peak: Option<f64>,
}

/// Получить расширенные сведения о треке по его id (включая жанры, исполнителей
/// и сводку кэша текста песни). `None` — трека нет в библиотеке.
pub fn get_track_details(
    conn: &Connection,
    track_id: i64,
) -> Result<Option<TrackDetailsRow>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT t.path, t.title, t.artist_name, t.album_title,
                COALESCE(aa.name, ''), t.year, t.disc_number, t.track_number,
                t.format, t.sample_rate, t.bit_depth, t.channels, t.duration_ms,
                t.file_size, t.mtime_ms, t.added_at, t.play_count, t.total_played_ms,
                t.last_played_at, t.rating, t.available,
                l.source, l.is_synced, l.offset_ms,
                t.rg_track_gain_db, t.rg_album_gain_db, t.rg_track_peak, t.rg_album_peak
         FROM tracks t
         LEFT JOIN albums a ON a.id = t.album_id
         LEFT JOIN artists aa ON aa.id = a.artist_id
         LEFT JOIN lyrics l ON l.track_id = t.id
         WHERE t.id = ?1",
    )?;
    let mut rows = stmt.query([track_id])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };

    let mut details = TrackDetailsRow {
        path: row.get(0)?,
        title: row.get(1)?,
        artist_name: row.get(2)?,
        artists: Vec::new(),
        album_title: row.get(3)?,
        album_artist_name: row.get(4)?,
        year: row.get(5)?,
        disc_number: row.get(6)?,
        track_number: row.get(7)?,
        format: row.get(8)?,
        sample_rate: row.get(9)?,
        bit_depth: row.get(10)?,
        channels: row.get(11)?,
        duration_ms: row.get(12)?,
        file_size: row.get(13)?,
        mtime_ms: row.get(14)?,
        added_at: row.get(15)?,
        play_count: row.get(16)?,
        total_played_ms: row.get(17)?,
        last_played_at: row.get(18)?,
        rating: row.get(19)?,
        available: row.get::<_, i64>(20)? != 0,
        genres: Vec::new(),
        lyrics_source: row.get(21)?,
        lyrics_synced: row.get::<_, Option<i64>>(22)?.unwrap_or(0) != 0,
        lyrics_offset_ms: row.get::<_, Option<i64>>(23)?.unwrap_or(0),
        rg_track_gain_db: row.get(24)?,
        rg_album_gain_db: row.get(25)?,
        rg_track_peak: row.get(26)?,
        rg_album_peak: row.get(27)?,
    };
    drop(rows);

    details.artists = query_string_column(
        conn,
        "SELECT ar.name FROM track_artists ta
         JOIN artists ar ON ar.id = ta.artist_id
         WHERE ta.track_id = ?1
         ORDER BY ta.position, ar.name COLLATE NOCASE",
        track_id,
    )?;
    details.genres = query_string_column(
        conn,
        "SELECT g.name FROM track_genres tg
         JOIN genres g ON g.id = tg.genre_id
         WHERE tg.track_id = ?1
         ORDER BY g.name COLLATE NOCASE",
        track_id,
    )?;

    Ok(Some(details))
}

/// Собрать первый столбец выборки в список строк.
fn query_string_column(
    conn: &Connection,
    sql: &str,
    track_id: i64,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([track_id], |row| row.get::<_, String>(0))?;
    rows.collect()
}

/// Все треки библиотеки (для страницы фонотеки). Максимум `limit` строк.
pub fn list_tracks(conn: &Connection, limit: i64) -> Result<Vec<TrackItem>, rusqlite::Error> {
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM tracks t
         LEFT JOIN albums a ON a.id = t.album_id
         LEFT JOIN artists aa ON aa.id = a.artist_id
         ORDER BY t.artist_name COLLATE NOCASE, t.album_title COLLATE NOCASE,
                  t.disc_number, t.track_number, t.title COLLATE NOCASE
         LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([limit], track_from_row)?;
    let mut items: Vec<TrackItem> = rows.collect::<Result<Vec<_>, _>>()?;
    attach_track_artists(conn, &mut items)?;
    attach_track_genres(conn, &mut items)?;
    Ok(items)
}

/// Пакетно дозаполнить `TrackItem.artists` и `TrackItem.album_artists` по
/// junction `track_artists` (один запрос на все треки выборки). Треки без
/// связей получают `[artist_name]` (если он непуст), чтобы фронтенд не терял
/// основного артиста. `album_artists` — упорядоченное объединение артистов
/// всех треков одного альбома (порядок треков выборки, затем позиция в треке),
/// чтобы совместный альбом отображал всех участников.
fn attach_track_artists(
    conn: &Connection,
    items: &mut [TrackItem],
) -> Result<(), rusqlite::Error> {
    use std::collections::HashMap;
    if items.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = items.iter().map(|t| t.id).collect();
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT ta.track_id, ar.name, t.album_id FROM track_artists ta
         JOIN artists ar ON ar.id = ta.artist_id
         JOIN tracks t ON t.id = ta.track_id
         WHERE ta.track_id IN ({placeholders})
         ORDER BY ta.track_id, ta.position"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    })?;
    let mut by_track: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let (track_id, name, _) = row?;
        by_track.entry(track_id).or_default().push(name);
    }
    // Объединение артистов по альбомам: первый проход по трекам выборки
    // (они уже упорядочены запросом), внутри трека — по позициям junction.
    let mut by_album: HashMap<i64, Vec<String>> = HashMap::new();
    for item in items.iter_mut() {
        item.artists = by_track.remove(&item.id).unwrap_or_else(|| {
            if item.artist_name.is_empty() {
                Vec::new()
            } else {
                vec![item.artist_name.clone()]
            }
        });
        if let Some(album_id) = item.album_id {
            let album_names = by_album.entry(album_id).or_default();
            for name in &item.artists {
                if !album_names.iter().any(|existing| existing == name) {
                    album_names.push(name.clone());
                }
            }
        }
    }
    for item in items.iter_mut() {
        if let Some(album_id) = item.album_id {
            // Значение из колонки albums.album_artists (точный список из тега
            // ALBUMARTIST) приоритетно; union по junction — только fallback
            // для альбомов, у которых колонка ещё не заполнена.
            if item.album_artists.is_empty() {
                item.album_artists = by_album.get(&album_id).cloned().unwrap_or_default();
            }
        }
    }
    Ok(())
}

/// Пакетно дозаполнить `TrackItem.genres` по junction `track_genres`/`genres`
/// (один запрос на все треки выборки). Названия упорядочены по жанру;
/// треки без жанров получают пустой список.
fn attach_track_genres(
    conn: &Connection,
    items: &mut [TrackItem],
) -> Result<(), rusqlite::Error> {
    use std::collections::HashMap;
    if items.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = items.iter().map(|t| t.id).collect();
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT tg.track_id, g.name FROM track_genres tg
         JOIN genres g ON g.id = tg.genre_id
         WHERE tg.track_id IN ({placeholders})
         ORDER BY tg.track_id, g.name COLLATE NOCASE"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut by_track: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let (track_id, name) = row?;
        by_track.entry(track_id).or_default().push(name);
    }
    for item in items.iter_mut() {
        item.genres = by_track.remove(&item.id).unwrap_or_default();
    }
    Ok(())
}

/// Минимальный снимок доступного трека для формирования очереди воспроизведения
/// (например, при перемешивании всей библиотеки без лимита выборки UI).
/// RG-гейны прокидываются в очередь для ReplayGain-обработки плеером.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayableTrack {
    pub id: i64,
    pub path: String,
    pub duration_ms: i64,
    pub rg_track_gain_db: Option<f64>,
    pub rg_album_gain_db: Option<f64>,
}

/// Все доступные (`available = 1`) треки фонотеки в естественном порядке
/// (без ограничения `TRACKS_LIMIT` для полноценной перемешки библиотеки).
pub fn list_playable_tracks(conn: &Connection) -> Result<Vec<PlayableTrack>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT id, path, duration_ms, rg_track_gain_db, rg_album_gain_db
         FROM tracks
         WHERE available = 1
         ORDER BY artist_name COLLATE NOCASE, album_title COLLATE NOCASE,
                  disc_number, track_number, title COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(PlayableTrack {
            id: row.get(0)?,
            path: row.get(1)?,
            duration_ms: row.get(2)?,
            rg_track_gain_db: row.get(3)?,
            rg_album_gain_db: row.get(4)?,
        })
    })?;
    rows.collect()
}

/// Полнотекстовый поиск по трекам (FTS5). Запрос разбивается на слова,
/// каждое оборачивается в кавычки (защита от спецсинтаксиса FTS).
///
/// Ошибка FTS (например, пустая фраза после санитизации) пробрасывается
/// наружу: фронтенд ловит её и откатывается на локальную подстрочную
/// фильтрацию вместо «тихого нулевого результата».
pub fn search_tracks(conn: &Connection, query: &str, limit: i64) -> Result<Vec<TrackItem>, rusqlite::Error> {
    // Запрос без буквенно-цифровых слов (например, только кавычки) не даёт
    // осмысленного FTS-запроса: сообщаем об ошибке, чтобы фронтенд откатился
    // на локальную подстрочную фильтрацию вместо пустой выдачи.
    let has_word = query.split_whitespace().any(|w| w.chars().any(char::is_alphanumeric));
    if !has_word {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let sanitized = sanitize_fts_query(query);
    if sanitized.is_empty() {
        return list_tracks(conn, limit);
    }
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM tracks_fts f
         JOIN tracks t ON t.id = f.rowid
         LEFT JOIN albums a ON a.id = t.album_id
         LEFT JOIN artists aa ON aa.id = a.artist_id
         WHERE tracks_fts MATCH ?1
         ORDER BY rank
         LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![sanitized, limit], track_from_row)?;
    let mut items = rows.collect::<Result<Vec<_>, _>>()?;
    attach_track_artists(conn, &mut items)?;
    attach_track_genres(conn, &mut items)?;
    Ok(items)
}

/// Обернуть каждое слово запроса в двойные кавычки, вырезав внутренние `\"`.
fn sanitize_fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|word| format!("\"{}\"", word.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// Журнал прослушиваний
// ---------------------------------------------------------------------------

/// Событие прослушивания одного трека: строка в `play_events` плюс бамп
/// агрегатов (`play_count`, `total_played_ms`, `last_played_at`) в `tracks`.
///
/// Пороговые решения (completed / partial / без события) вычисляет вызывающая
/// сторона — слой событий плеера, не БД: `record_play_event` пишет ровно то,
/// что ему передали.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayEvent {
    /// Идентификатор трека (`tracks.id`).
    pub track_id: i64,
    /// Момент события, мс от эпохи Unix (колонка TEXT — SQLite сохранит
    /// целое в текстовом виде, совместимо с динамической типизацией SQLite).
    pub played_at: i64,
    /// Сколько было прослушано в рамках события, мс.
    pub played_ms: i64,
    /// Дослушано до конца (или до порога 90% длительности).
    pub completed: bool,
}

/// Записывает событие прослушивания атомарно: INSERT в `play_events` и
/// обновление агрегатов трека в одной транзакции `IMMEDIATE` (чтение и запись
/// в одном шаге — защита от гонок между потоками-писателями).
pub fn record_play_event(conn: &mut Connection, event: PlayEvent) -> Result<(), rusqlite::Error> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO play_events (track_id, played_at, played_ms, completed)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![event.track_id, event.played_at, event.played_ms, event.completed as i64],
    )?;
    tx.execute(
        "UPDATE tracks
         SET play_count = play_count + 1,
             total_played_ms = total_played_ms + ?2,
             last_played_at = ?3
         WHERE id = ?1",
        rusqlite::params![event.track_id, event.played_ms, event.played_at],
    )?;
    tx.commit()
}

// ---------------------------------------------------------------------------
// Ошибки слоя БД
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    NotFound(String),
    InvalidFolder(String),
    InvalidInput(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "Ошибка БД: {e}"),
            DbError::NotFound(msg) => write!(f, "Не найдено: {msg}"),
            DbError::InvalidFolder(msg) => write!(f, "Некорректная папка: {msg}"),
            DbError::InvalidInput(msg) => write!(f, "Некорректные данные: {msg}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sql(e)
    }
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------


pub fn get_track_path(conn: &Connection, track_id: i64) -> Result<Option<String>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT path FROM tracks WHERE id = ?1")?;
    let mut rows = stmt.query([track_id])?;
    if let Some(row) = rows.next()? {
        Ok(Some(row.get(0)?))
    } else {
        Ok(None)
    }
}

pub fn set_album_cover(
    conn: &Connection,
    album_id: i64,
    cover_path: Option<&str>,
    cover_source_hash: Option<&str>,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "UPDATE albums SET cover_path = ?1, cover_source_hash = ?2 WHERE id = ?3",
        rusqlite::params![cover_path, cover_source_hash, album_id],
    )?;
    Ok(())
}

pub fn get_album_cover_state(
    conn: &Connection,
    album_id: i64,
) -> Result<Option<(Option<String>, Option<String>)>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT cover_path, cover_source_hash FROM albums WHERE id = ?1")?;
    let mut rows = stmt.query([album_id])?;
    if let Some(row) = rows.next()? {
        Ok(Some((row.get(0)?, row.get(1)?)))
    } else {
        Ok(None)
    }
}

pub fn upsert_lyrics(
    conn: &Connection,
    track_id: i64,
    source: &str,
    is_synced: bool,
    content: &str,
    offset_ms: i64,
) -> Result<(), rusqlite::Error> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        .to_string();
    conn.execute(
        "INSERT INTO lyrics (track_id, source, is_synced, content, offset_ms, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(track_id) DO UPDATE SET
             source = excluded.source,
             is_synced = excluded.is_synced,
             content = excluded.content,
             offset_ms = excluded.offset_ms,
             updated_at = excluded.updated_at",
        rusqlite::params![track_id, source, is_synced as i64, content, offset_ms, now],
    )?;
    Ok(())
}

pub fn get_cached_lyrics(
    conn: &Connection,
    track_id: i64,
) -> Result<Option<crate::lyrics::TrackLyrics>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT source, is_synced, content FROM lyrics WHERE track_id = ?1")?;
    let mut rows = stmt.query([track_id])?;
    if let Some(row) = rows.next()? {
        let source: String = row.get(0)?;
        let is_synced: bool = row.get::<_, i64>(1)? != 0;
        let content: String = row.get(2)?;
        let mut lyrics = crate::lyrics::parse_lrc(&content);
        lyrics.source = source;
        lyrics.is_synced = is_synced;
        Ok(Some(lyrics))
    } else {
        Ok(None)
    }
}

// ---------------------------------------------------------------------------
// Плейлисты и «Избранное» (треки + альбомы)
// ---------------------------------------------------------------------------

pub const FAVORITES_SYSTEM_KEY: &str = "favorites";
pub const FAVORITES_PLAYLIST_NAME: &str = "Избранное";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub is_favorites: bool,
    pub track_ids: Vec<i64>,
    /// Пользовательская обложка (путь внутри каталога covers) или NULL — коллаж из треков.
    pub cover_path: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Гарантировать наличие системного плейлиста «Избранное» в БД и вернуть его id.
pub fn ensure_favorites_playlist(conn: &Connection) -> Result<i64, rusqlite::Error> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM playlists WHERE system_key = ?1",
        [FAVORITES_SYSTEM_KEY],
        |row| row.get::<_, i64>(0),
    ) {
        return Ok(id);
    }

    // Если в старой БД пользователь уже создавал плейлист «Избранное» —
    // помечаем его системным ключом вместо ошибки UNIQUE(name).
    if let Ok(existing_id) = conn.query_row(
        "SELECT id FROM playlists WHERE name = ?1 COLLATE NOCASE",
        [FAVORITES_PLAYLIST_NAME],
        |row| row.get::<_, i64>(0),
    ) {
        conn.execute(
            "UPDATE playlists SET system_key = ?1 WHERE id = ?2",
            rusqlite::params![FAVORITES_SYSTEM_KEY, existing_id],
        )?;
        return Ok(existing_id);
    }

    conn.execute(
        "INSERT INTO playlists (name, system_key, created_at, updated_at)
         VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        rusqlite::params![FAVORITES_PLAYLIST_NAME, FAVORITES_SYSTEM_KEY],
    )?;
    Ok(conn.last_insert_rowid())
}

fn load_playlist_track_ids(
    conn: &Connection,
    playlist_id: i64,
    newest_first: bool,
) -> Result<Vec<i64>, rusqlite::Error> {
    let sql = if newest_first {
        "SELECT pt.track_id
         FROM playlist_tracks pt
         JOIN tracks t ON t.id = pt.track_id
         WHERE pt.playlist_id = ?1 AND t.available = 1
         ORDER BY pt.position DESC"
    } else {
        "SELECT pt.track_id
         FROM playlist_tracks pt
         JOIN tracks t ON t.id = pt.track_id
         WHERE pt.playlist_id = ?1 AND t.available = 1
         ORDER BY pt.position ASC"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([playlist_id], |row| row.get::<_, i64>(0))?;
    rows.collect()
}

/// Список всех плейлистов: первым всегда «Избранное», далее пользовательские по дате.
pub fn list_playlists(conn: &Connection) -> Result<Vec<PlaylistItem>, rusqlite::Error> {
    ensure_favorites_playlist(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, description, system_key, cover_path, created_at, updated_at
         FROM playlists
         ORDER BY CASE WHEN system_key = ?1 THEN 0 ELSE 1 END, created_at DESC, id DESC",
    )?;
    let raw: Vec<(i64, String, String, Option<String>, Option<String>, String, String)> = stmt
        .query_map([FAVORITES_SYSTEM_KEY], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut result = Vec::with_capacity(raw.len());
    for (id, name, description, system_key, cover_path, created_at, updated_at) in raw {
        let is_favorites = system_key.as_deref() == Some(FAVORITES_SYSTEM_KEY);
        let track_ids = load_playlist_track_ids(conn, id, is_favorites)?;
        result.push(PlaylistItem {
            id,
            name,
            description,
            is_favorites,
            track_ids,
            cover_path,
            created_at,
            updated_at,
        });
    }
    Ok(result)
}

/// Переключить статус «Избранное» для трека. Возвращает новое состояние (`true` = добавлен).
pub fn toggle_favorite_track(conn: &Connection, track_id: i64) -> Result<bool, rusqlite::Error> {
    let fav_id = ensure_favorites_playlist(conn)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2)",
        rusqlite::params![fav_id, track_id],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;

    if exists {
        conn.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
            rusqlite::params![fav_id, track_id],
        )?;
        conn.execute(
            "UPDATE playlists SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [fav_id],
        )?;
        Ok(false)
    } else {
        let next_pos: i64 = conn.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM playlist_tracks WHERE playlist_id = ?1",
            [fav_id],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            rusqlite::params![fav_id, track_id, next_pos],
        )?;
        conn.execute(
            "UPDATE playlists SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [fav_id],
        )?;
        Ok(true)
    }
}

/// Список ID избранных альбомов (свежедобавленные сверху).
pub fn list_favorite_albums(conn: &Connection) -> Result<Vec<i64>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT album_id FROM favorite_albums ORDER BY added_at DESC, rowid DESC",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
    rows.collect()
}

/// Переключить статус «Избранное» для альбома. Возвращает новое состояние (`true` = добавлен).
pub fn toggle_favorite_album(conn: &Connection, album_id: i64) -> Result<bool, rusqlite::Error> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM favorite_albums WHERE album_id = ?1)",
        [album_id],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if exists {
        conn.execute("DELETE FROM favorite_albums WHERE album_id = ?1", [album_id])?;
        Ok(false)
    } else {
        conn.execute(
            "INSERT INTO favorite_albums (album_id, added_at)
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            [album_id],
        )?;
        Ok(true)
    }
}

/// Создать пользовательский плейлист (опционально сразу с первым треком).
pub fn create_playlist(
    conn: &Connection,
    name: &str,
    initial_track_id: Option<i64>,
) -> Result<PlaylistItem, DbError> {
    create_playlist_with_description(conn, name, initial_track_id, "")
}

/// Создать пользовательский плейлист с описанием (опционально сразу с первым треком).
pub fn create_playlist_with_description(
    conn: &Connection,
    name: &str,
    initial_track_id: Option<i64>,
    description: &str,
) -> Result<PlaylistItem, DbError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DbError::InvalidInput("Название плейлиста не может быть пустым".into()));
    }
    let trimmed_desc = description.trim();
    conn.execute(
        "INSERT INTO playlists (name, description, created_at, updated_at)
         VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        rusqlite::params![trimmed, trimmed_desc],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            DbError::InvalidInput(format!(
                "Плейлист с названием «{trimmed}» уже существует"
            ))
        }
        other => DbError::Sql(other),
    })?;
    let id = conn.last_insert_rowid();

    if let Some(track_id) = initial_track_id {
        add_track_to_playlist(conn, id, track_id).map_err(DbError::Sql)?;
    }

    let (created_at, updated_at): (String, String) = conn
        .query_row(
            "SELECT created_at, updated_at FROM playlists WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(DbError::Sql)?;
    let track_ids = load_playlist_track_ids(conn, id, false).map_err(DbError::Sql)?;

    Ok(PlaylistItem {
        id,
        name: trimmed.to_string(),
        description: trimmed_desc.to_string(),
        is_favorites: false,
        track_ids,
        cover_path: None,
        created_at,
        updated_at,
    })
}

/// Добавить трек в плейлист (без дубликатов). Возвращает `true`, если трек добавлен.
pub fn add_track_to_playlist(
    conn: &Connection,
    playlist_id: i64,
    track_id: i64,
) -> Result<bool, rusqlite::Error> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2)",
        rusqlite::params![playlist_id, track_id],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if exists {
        return Ok(false);
    }
    let next_pos: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM playlist_tracks WHERE playlist_id = ?1",
        [playlist_id],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at)
         VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
        rusqlite::params![playlist_id, track_id, next_pos],
    )?;
    conn.execute(
        "UPDATE playlists SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
        [playlist_id],
    )?;
    Ok(true)
}

/// Удалить трек из плейлиста. Возвращает `true`, если запись была удалена.
pub fn remove_track_from_playlist(
    conn: &Connection,
    playlist_id: i64,
    track_id: i64,
) -> Result<bool, rusqlite::Error> {
    let deleted = conn.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
        rusqlite::params![playlist_id, track_id],
    )?;
    if deleted > 0 {
        conn.execute(
            "UPDATE playlists SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
            [playlist_id],
        )?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Удалить пользовательский плейлист целиком (вместе с его треками — каскад).
/// Системный плейлист «Избранное» удалить нельзя.
/// Возвращает прежний `cover_path`, чтобы вызывающая сторона удалила файл обложки.
pub fn delete_playlist(conn: &Connection, playlist_id: i64) -> Result<Option<String>, DbError> {
    let (system_key, cover_path): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT system_key, cover_path FROM playlists WHERE id = ?1",
            [playlist_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(DbError::Sql)?
        .ok_or_else(|| DbError::NotFound(format!("Плейлист #{playlist_id} не найден")))?;

    if system_key.is_some() {
        return Err(DbError::InvalidInput(
            "Системный плейлист «Избранное» нельзя удалить".into(),
        ));
    }

    let deleted = conn
        .execute("DELETE FROM playlists WHERE id = ?1", [playlist_id])
        .map_err(DbError::Sql)?;
    if deleted == 0 {
        return Err(DbError::NotFound(format!("Плейлист #{playlist_id} не найден")));
    }
    Ok(cover_path)
}

/// Переименовать плейлист. Системный «Избранное» переименовывать нельзя;
/// дубликат имени (без учёта регистра) — явная ошибка валидации.
pub fn rename_playlist(conn: &Connection, playlist_id: i64, new_name: &str) -> Result<(), DbError> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(DbError::InvalidInput(
            "Название плейлиста не может быть пустым".into(),
        ));
    }

    let (old_name, system_key): (String, Option<String>) = conn
        .query_row(
            "SELECT name, system_key FROM playlists WHERE id = ?1",
            [playlist_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(DbError::Sql)?
        .ok_or_else(|| DbError::NotFound(format!("Плейлист #{playlist_id} не найден")))?;

    if system_key.is_some() {
        return Err(DbError::InvalidInput(
            "Системный плейлист «Избранное» нельзя переименовать".into(),
        ));
    }
    if old_name.eq_ignore_ascii_case(trimmed) {
        // Имя не изменилось (в т.ч. отличается только регистром) — обновляем
        // только регистр, UNIQUE(name COLLATE NOCASE) конфликта не даёт.
        conn.execute(
            "UPDATE playlists SET name = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2",
            rusqlite::params![trimmed, playlist_id],
        )
        .map_err(DbError::Sql)?;
        return Ok(());
    }

    let updated = conn
        .execute(
            "UPDATE playlists
             SET name = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2",
            rusqlite::params![trimmed, playlist_id],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                DbError::InvalidInput(format!(
                    "Плейлист с названием «{trimmed}» уже существует"
                ))
            }
            other => DbError::Sql(other),
        })?;
    if updated == 0 {
        return Err(DbError::NotFound(format!("Плейлист #{playlist_id} не найден")));
    }
    Ok(())
}

/// Обновить название и описание пользовательского плейлиста.
/// Системный «Избранное» редактировать нельзя; дубликат имени (без учёта
/// регистра) возвращает `DbError::InvalidInput`.
pub fn update_playlist(
    conn: &Connection,
    playlist_id: i64,
    new_name: &str,
    new_description: &str,
) -> Result<PlaylistItem, DbError> {
    let trimmed_name = new_name.trim();
    if trimmed_name.is_empty() {
        return Err(DbError::InvalidInput(
            "Название плейлиста не может быть пустым".into(),
        ));
    }
    let trimmed_desc = new_description.trim();

    let (system_key, cover_path, created_at): (Option<String>, Option<String>, String) = conn
        .query_row(
            "SELECT system_key, cover_path, created_at FROM playlists WHERE id = ?1",
            [playlist_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(DbError::Sql)?
        .ok_or_else(|| DbError::NotFound(format!("Плейлист #{playlist_id} не найден")))?;

    if system_key.is_some() {
        return Err(DbError::InvalidInput(
            "Системный плейлист «Избранное» нельзя редактировать".into(),
        ));
    }

    conn.execute(
        "UPDATE playlists
         SET name = ?1, description = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?3",
        rusqlite::params![trimmed_name, trimmed_desc, playlist_id],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            DbError::InvalidInput(format!(
                "Плейлист с названием «{trimmed_name}» уже существует"
            ))
        }
        other => DbError::Sql(other),
    })?;

    let updated_at: String = conn
        .query_row(
            "SELECT updated_at FROM playlists WHERE id = ?1",
            [playlist_id],
            |row| row.get(0),
        )
        .map_err(DbError::Sql)?;
    let track_ids = load_playlist_track_ids(conn, playlist_id, false).map_err(DbError::Sql)?;

    Ok(PlaylistItem {
        id: playlist_id,
        name: trimmed_name.to_string(),
        description: trimmed_desc.to_string(),
        is_favorites: false,
        track_ids,
        cover_path,
        created_at,
        updated_at,
    })
}

/// Записать пользовательскую обложку плейлиста (путь к копии внутри каталога
/// covers). Возвращает прежний `cover_path`, чтобы вызывающая сторона удалила
/// заменённый файл.
pub fn set_playlist_cover_path(
    conn: &Connection,
    playlist_id: i64,
    cover_path: &str,
) -> Result<Option<String>, DbError> {
    let playlist_exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM playlists WHERE id = ?1",
            [playlist_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(DbError::Sql)?;
    if playlist_exists.is_none() {
        return Err(DbError::NotFound(format!("Плейлист #{playlist_id} не найден")));
    }

    let old_path: Option<String> = match conn.query_row(
        "SELECT cover_path FROM playlists WHERE id = ?1",
        [playlist_id],
        |row| row.get::<_, Option<String>>(0),
    ) {
        Ok(path) => path,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(DbError::NotFound(format!("Плейлист #{playlist_id} не найден")))
        }
        Err(e) => return Err(DbError::Sql(e)),
    };
    conn.execute(
        "UPDATE playlists
         SET cover_path = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?2",
        rusqlite::params![cover_path, playlist_id],
    )
    .map_err(DbError::Sql)?;
    Ok(old_path)
}

/// Убрать пользовательскую обложку плейлиста (вернуться к коллажу из треков).
/// Возвращает прежний `cover_path` для удаления файла вызывающей стороной.
pub fn clear_playlist_cover_path(
    conn: &Connection,
    playlist_id: i64,
) -> Result<Option<String>, DbError> {
    let old_path: Option<String> = match conn.query_row(
        "SELECT cover_path FROM playlists WHERE id = ?1",
        [playlist_id],
        |row| row.get::<_, Option<String>>(0),
    ) {
        Ok(path) => path,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(DbError::NotFound(format!("Плейлист #{playlist_id} не найден")))
        }
        Err(e) => return Err(DbError::Sql(e)),
    };
    conn.execute(
        "UPDATE playlists
         SET cover_path = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?1",
        [playlist_id],
    )
    .map_err(DbError::Sql)?;
    Ok(old_path)
}

/// Трек плейлиста для экспорта (данные нужны писателю M3U8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistExportTrack {
    pub path: String,
    pub title: String,
    pub artist_name: String,
    pub duration_ms: i64,
}

/// Доступные треки плейлиста в порядке позиций — для экспорта в M3U8.
pub fn get_playlist_export_tracks(
    conn: &Connection,
    playlist_id: i64,
) -> Result<Vec<PlaylistExportTrack>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT t.path, t.title, t.artist_name, t.duration_ms
         FROM playlist_tracks pt
         JOIN tracks t ON t.id = pt.track_id
         WHERE pt.playlist_id = ?1 AND t.available = 1
         ORDER BY pt.position ASC",
    )?;
    let rows = stmt.query_map([playlist_id], |row| {
        Ok(PlaylistExportTrack {
            path: row.get(0)?,
            title: row.get(1)?,
            artist_name: row.get(2)?,
            duration_ms: row.get(3)?,
        })
    })?;
    rows.collect()
}

/// Итог импорта плейлиста.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub playlist: PlaylistItem,
    /// Записей файла, сопоставленных с треками фонотеки.
    pub resolved: usize,
    /// Записей файла, не найденных в фонотеке (пропущены).
    pub skipped: usize,
}

/// Импортировать плейлист из списка путей M3U8: сопоставление только по пути
/// файла (регистронезависимо), ненайденные записи пропускаются. Имя — из
/// переданного параметра (обычно имя файла без расширения); дубликат имени —
/// явная ошибка валидации.
pub fn import_playlist_from_paths(
    conn: &Connection,
    playlist_name: &str,
    paths: &[String],
) -> Result<ImportReport, DbError> {
    use std::collections::HashMap;

    // Карта путей фонотеки: путь хранится как есть, сопоставление — по
    // Unicode-нижнему регистру (NOCASE в SQLite не сворачивает кириллицу).
    let mut by_lower_path: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT id, path FROM tracks")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, path) = row?;
            by_lower_path.insert(path.to_lowercase(), id);
        }
    }

    let playlist = match create_playlist(conn, playlist_name, None) {
        Ok(playlist) => playlist,
        Err(DbError::Sql(rusqlite::Error::SqliteFailure(err, _)))
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(DbError::InvalidInput(format!(
                "Плейлист с названием «{}» уже существует",
                playlist_name.trim()
            )));
        }
        Err(other) => return Err(other),
    };

    let mut resolved = 0usize;
    let mut skipped = 0usize;
    for path in paths {
        match by_lower_path.get(&path.to_lowercase()) {
            Some(track_id) => {
                resolved += 1;
                // Дубликаты внутри плейлиста отсеет add_track_to_playlist.
                add_track_to_playlist(conn, playlist.id, *track_id).map_err(DbError::Sql)?;
            }
            None => skipped += 1,
        }
    }

    let track_ids = load_playlist_track_ids(conn, playlist.id, false).map_err(DbError::Sql)?;
    Ok(ImportReport {
        playlist: PlaylistItem { track_ids, ..playlist },
        resolved,
        skipped,
    })
}

/// Прочитать значение настройки по ключу из таблицы `settings`.
pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>, rusqlite::Error> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
}

/// Сохранить (или обновить) настройку по ключу в таблице `settings`.
pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), rusqlite::Error> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn mem_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn
    }

    #[test]
    fn schema_applies_idempotently() {
        let conn = mem_conn();
        init(&conn).expect("повторное применение схемы не должно падать");
    }

    #[test]
    fn schema_v6_creates_mix_snapshots_table() {
        let conn = mem_conn();
        let v6: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_version WHERE version = 6)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(v6, "схема v6 должна быть отмечена в schema_version");

        conn.execute(
            "INSERT INTO mix_snapshots (mix_id, kind, period, bucket, payload, built_at)
             VALUES ('mix-daily', 'daily', 'day', 20000, '{}', '2026-12-19T00:00:00Z')",
            [],
        )
        .unwrap();

        // CHECK-ограничения отклоняют неизвестные kind/period.
        assert!(conn
            .execute(
                "INSERT INTO mix_snapshots (mix_id, kind, period, bucket, payload, built_at)
                 VALUES ('mix-x', 'unknown', 'day', 1, '{}', '2026-12-19T00:00:00Z')",
                [],
            )
            .is_err());
        assert!(conn
            .execute(
                "INSERT INTO mix_snapshots (mix_id, kind, period, bucket, payload, built_at)
                 VALUES ('mix-y', 'daily', 'month', 1, '{}', '2026-12-19T00:00:00Z')",
                [],
            )
            .is_err());

        // Повторный init идемпотентен и не теряет данные снимка.
        init(&conn).unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM mix_snapshots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn migrate_v7_adds_replaygain_columns() {
        let conn = mem_conn();

        // Эмуляция БД схемы v6: удаляем rg-колонки и отметку v7.
        for column in [
            "rg_track_gain_db",
            "rg_album_gain_db",
            "rg_track_peak",
            "rg_album_peak",
        ] {
            conn.execute(
                &format!("ALTER TABLE tracks DROP COLUMN {column}"),
                [],
            )
            .unwrap();
        }
        conn.execute("DELETE FROM schema_version WHERE version = 7", [])
            .unwrap();

        // Миграция добавляет колонки.
        init(&conn).unwrap();
        let cols: Vec<String> = {
            let mut stmt = conn.prepare("PRAGMA table_info(tracks)").unwrap();
            stmt.query_map([], |row| row.get::<_, String>(1))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        for column in [
            "rg_track_gain_db",
            "rg_album_gain_db",
            "rg_track_peak",
            "rg_album_peak",
        ] {
            assert!(
                cols.iter().any(|c| c == column),
                "после миграции должна быть колонка {column}"
            );
        }
        assert!(
            get_setting(&conn, "rg_backfill_done").unwrap().is_none(),
            "миграция должна сбрасывать флаг бэкфилла ReplayGain"
        );

        // Повторный init идемпотентен.
        init(&conn).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM schema_version WHERE version = 7",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn folder_crud_roundtrip() {
        let conn = mem_conn();
        let tmp = std::env::temp_dir();
        let folder = add_folder(&conn, tmp.to_str().unwrap(), true).unwrap();
        assert!(folder.recursive);
        assert_eq!(list_folders(&conn).unwrap().len(), 1);
        remove_folder(&conn, folder.id).unwrap();
        assert!(list_folders(&conn).unwrap().is_empty());
        assert!(get_folder(&conn, folder.id).is_err());
    }

    #[test]
    fn add_folder_rejects_nonexistent_path() {
        let conn = mem_conn();
        let err = add_folder(&conn, "Z:/точно/нет/такой/папки", true).unwrap_err();
        assert!(matches!(err, DbError::InvalidFolder(_)));
    }

    /// Вставить трек с минимально валидным набором колонок.
    fn insert_track(conn: &Connection, path: &str, album_id: i64, artist_id: i64) -> i64 {
        conn.execute(
            "INSERT INTO tracks (path, title, album_id, artist_id, format, duration_ms,
                 added_at, artist_name, album_title)
             VALUES (?1, ?2, ?3, ?4, 'flac', 1000,
                 '2026-01-01T00:00:00Z', 'artist', 'album')",
            rusqlite::params![path, path, album_id, artist_id],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn temp_subdir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mmplayer-lib-reset-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn track_details_include_metadata_genres_artists_and_lyrics() {
        let conn = mem_conn();
        conn.execute("INSERT INTO artists (name) VALUES ('Main Artist')", [])
            .unwrap();
        let artist_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO albums (title, artist_id, created_at)
             VALUES ('Album X', ?1, '2026-01-01T00:00:00Z')",
            [artist_id],
        )
        .unwrap();
        let album_id = conn.last_insert_rowid();
        let track_id = insert_track(&conn, "C:/music/x.flac", album_id, artist_id);
        conn.execute(
            "UPDATE tracks SET year = 2024, track_number = 3, disc_number = 1,
                 sample_rate = 44100, bit_depth = 16, channels = 2, file_size = 12345,
                 mtime_ms = 1700000000000,
                 play_count = 7, total_played_ms = 90000, rating = 4,
                 last_played_at = '2026-02-01T00:00:00Z'
             WHERE id = ?1",
            [track_id],
        )
        .unwrap();
        conn.execute("INSERT INTO genres (name) VALUES ('Jazz')", [])
            .unwrap();
        let genre_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO track_genres (track_id, genre_id) VALUES (?1, ?2)",
            [track_id, genre_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO track_artists (track_id, artist_id, position) VALUES (?1, ?2, 0)",
            [track_id, artist_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO lyrics (track_id, source, is_synced, content, offset_ms, updated_at)
             VALUES (?1, 'lrc', 1, '[00:01]hi', 250, '2026-01-01T00:00:00Z')",
            [track_id],
        )
        .unwrap();

        let details = get_track_details(&conn, track_id)
            .unwrap()
            .expect("трек должен найтись");
        assert_eq!(details.path, "C:/music/x.flac");
        assert_eq!(details.album_title, "album");
        assert_eq!(details.album_artist_name, "Main Artist");
        assert_eq!(details.year, Some(2024));
        assert_eq!(details.track_number, Some(3));
        assert_eq!(details.disc_number, Some(1));
        assert_eq!(details.sample_rate, Some(44_100));
        assert_eq!(details.file_size, Some(12_345));
        assert_eq!(details.mtime_ms, Some(1_700_000_000_000));
        assert_eq!(details.play_count, 7);
        assert_eq!(details.total_played_ms, 90_000);
        assert_eq!(details.rating, 4);
        assert!(details.available);
        assert_eq!(details.artists, vec!["Main Artist"]);
        assert_eq!(details.genres, vec!["Jazz"]);
        assert_eq!(details.lyrics_source.as_deref(), Some("lrc"));
        assert!(details.lyrics_synced);
        assert_eq!(details.lyrics_offset_ms, 250);

        assert!(get_track_details(&conn, track_id + 1).unwrap().is_none());
    }

    #[test]
    fn reset_library_clears_library_and_keeps_playlists_settings_eq() {
        let conn = mem_conn();
        let dir = temp_subdir("reset");
        let _folder = add_folder(&conn, dir.to_str().unwrap(), true).unwrap();

        conn.execute("INSERT INTO artists (name) VALUES ('Artist')", []).unwrap();
        let artist_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO albums (title, artist_id, cover_path, created_at)
             VALUES ('Album', ?1, 'C:/covers/x.jpg', '2026-01-01T00:00:00Z')",
            [artist_id],
        )
        .unwrap();
        let album_id = conn.last_insert_rowid();
        let track_id = insert_track(&conn, "C:/music/a.flac", album_id, artist_id);

        conn.execute("INSERT INTO genres (name) VALUES ('Rock')", []).unwrap();
        let genre_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO track_genres (track_id, genre_id) VALUES (?1, ?2)",
            [track_id, genre_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO track_artists (track_id, artist_id, position) VALUES (?1, ?2, 0)",
            [track_id, artist_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO play_events (track_id, played_at, played_ms, completed)
             VALUES (?1, '2026-01-01T00:00:00Z', 1000, 1)",
            [track_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO lyrics (track_id, source, content, updated_at)
             VALUES (?1, 'plain', 'text', '2026-01-01T00:00:00Z')",
            [track_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO favorite_albums (album_id, added_at)
             VALUES (?1, '2026-01-01T00:00:00Z')",
            [album_id],
        )
        .unwrap();
        // «Избранное» уже создано init-ом — берём его и добавляем трек.
        let playlist_id: i64 = conn
            .query_row(
                "SELECT id FROM playlists WHERE system_key = 'favorites'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, 0, '2026-01-01T00:00:00Z')",
            [playlist_id, track_id],
        )
        .unwrap();
        conn.execute("INSERT INTO settings (key, value) VALUES ('k', 'v')", []).unwrap();
        conn.execute(
            "INSERT INTO playback_state (id, updated_at)
             VALUES (1, '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO mix_snapshots (mix_id, kind, period, bucket, payload, built_at)
             VALUES ('mix-daily', 'daily', 'day', 20000, '{}', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();

        let covers = reset_library(&conn).unwrap();
        assert_eq!(covers, vec!["C:/covers/x.jpg".to_string()]);

        for table in [
            "tracks", "albums", "artists", "genres", "track_artists", "track_genres",
            "play_events", "lyrics", "favorite_albums", "folders", "playback_state",
            "mix_snapshots",
        ] {
            let n: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "таблица {table} должна быть пуста после сброса");
        }
        // FTS-индекс чистится триггером tracks_fts_delete.
        let fts: i64 = conn
            .query_row("SELECT count(*) FROM tracks_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts, 0);

        // Плейлист остаётся, но без треков.
        let playlists: i64 = conn
            .query_row("SELECT count(*) FROM playlists", [], |r| r.get(0))
            .unwrap();
        assert_eq!(playlists, 1);
        let playlist_tracks: i64 = conn
            .query_row("SELECT count(*) FROM playlist_tracks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(playlist_tracks, 0);

        // Настройки и EQ-пресеты не трогаются.
        let settings: i64 = conn
            .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert!(settings >= 1);
        let presets: i64 = conn
            .query_row("SELECT count(*) FROM eq_presets", [], |r| r.get(0))
            .unwrap();
        assert!(presets >= 1);
    }

    #[test]
    fn remove_folder_clears_only_that_folder_index() {
        let conn = mem_conn();
        let dir_a = temp_subdir("folder-a");
        let dir_b = temp_subdir("folder-b");
        let folder_a = add_folder(&conn, dir_a.to_str().unwrap(), true).unwrap();
        let folder_b = add_folder(&conn, dir_b.to_str().unwrap(), true).unwrap();
        assert_ne!(folder_a.id, folder_b.id);

        conn.execute("INSERT INTO artists (name) VALUES ('Artist')", []).unwrap();
        let artist_id = conn.last_insert_rowid();
        // Альбом общий для двух папок: должен выжить вместе с треком из B.
        conn.execute(
            "INSERT INTO albums (title, artist_id, created_at)
             VALUES ('Shared', ?1, '2026-01-01T00:00:00Z')",
            [artist_id],
        )
        .unwrap();
        let shared_album = conn.last_insert_rowid();
        // Альбом целиком в папке A: должен исчезнуть.
        conn.execute(
            "INSERT INTO albums (title, artist_id, created_at)
             VALUES ('OnlyA', ?1, '2026-01-01T00:00:00Z')",
            [artist_id],
        )
        .unwrap();
        let only_a_album = conn.last_insert_rowid();

        let path = |dir: &std::path::Path, name: &str| {
            dir.join(name).to_string_lossy().into_owned()
        };
        let t1 = insert_track(&conn, &path(&dir_a, "a1.flac"), shared_album, artist_id);
        let _t2 = insert_track(&conn, &path(&dir_a, "sub/a2.flac"), only_a_album, artist_id);
        let _t3 = insert_track(&conn, &path(&dir_b, "b1.flac"), shared_album, artist_id);
        let _t4 = insert_track(
            &conn,
            &path(&dir_b, "b2.flac"),
            shared_album,
            artist_id,
        );
        // Недоступный трек папки A тоже должен быть удалён.
        conn.execute(
            "UPDATE tracks SET available = 0 WHERE id = ?1",
            [t1],
        )
        .unwrap();

        let covers = remove_folder(&conn, folder_a.id).unwrap();
        assert!(covers.is_empty());

        let remaining: Vec<String> = {
            let mut stmt = conn.prepare("SELECT path FROM tracks ORDER BY path").unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(remaining.len(), 2, "должны остаться только треки папки B");
        assert!(remaining.iter().all(|p| p.starts_with(dir_b.to_str().unwrap())));

        // Общий альбом выжил (есть доступный трек из B), альбом только из A удалён.
        let albums: Vec<String> = {
            let mut stmt = conn.prepare("SELECT title FROM albums ORDER BY title").unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(albums, vec!["Shared".to_string()]);

        // Исполнитель держится за треки папки B и альбом Shared.
        let artists: i64 = conn
            .query_row("SELECT count(*) FROM artists", [], |r| r.get(0))
            .unwrap();
        assert_eq!(artists, 1);

        // Папка A удалена, папка B на месте.
        assert_eq!(list_folders(&conn).unwrap().len(), 1);
        assert!(get_folder(&conn, folder_b.id).is_ok());
    }

    #[test]
    fn remove_folder_does_not_return_cover_paths_still_referenced() {
        let conn = mem_conn();
        let dir_a = temp_subdir("cover-a");
        let dir_b = temp_subdir("cover-b");
        let folder_a = add_folder(&conn, dir_a.to_str().unwrap(), true).unwrap();
        add_folder(&conn, dir_b.to_str().unwrap(), true).unwrap();

        conn.execute("INSERT INTO artists (name) VALUES ('Artist')", []).unwrap();
        let artist_id = conn.last_insert_rowid();
        let shared_cover = "C:\\data\\covers\\shared-hash.jpg";
        let unique_cover = "C:\\data\\covers\\unique-hash.jpg";

        conn.execute(
            "INSERT INTO albums (title, artist_id, cover_path, created_at)
             VALUES ('SharedCover', ?1, ?2, '2026-01-01T00:00:00Z')",
            rusqlite::params![artist_id, shared_cover],
        )
        .unwrap();
        let shared_album = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO albums (title, artist_id, cover_path, created_at)
             VALUES ('UniqueCover', ?1, ?2, '2026-01-01T00:00:00Z')",
            rusqlite::params![artist_id, unique_cover],
        )
        .unwrap();
        let unique_album = conn.last_insert_rowid();

        let path = |dir: &std::path::Path, name: &str| {
            dir.join(name).to_string_lossy().into_owned()
        };
        insert_track(&conn, &path(&dir_a, "a1.flac"), shared_album, artist_id);
        insert_track(&conn, &path(&dir_a, "a2.flac"), unique_album, artist_id);
        insert_track(&conn, &path(&dir_b, "b1.flac"), shared_album, artist_id);

        let covers = remove_folder(&conn, folder_a.id).unwrap();
        assert_eq!(
            covers,
            vec![unique_cover.to_string()],
            "общая обложка осталась занята альбомом из другой папки и не возвращается"
        );
    }

    #[test]
    fn remove_folder_is_case_insensitive_on_windows_paths() {
        let conn = mem_conn();
        let dir = temp_subdir("case");
        let folder = add_folder(&conn, dir.to_str().unwrap(), true).unwrap();

        conn.execute("INSERT INTO artists (name) VALUES ('A')", []).unwrap();
        let artist_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO albums (title, artist_id, created_at)
             VALUES ('X', ?1, '2026-01-01T00:00:00Z')",
            [artist_id],
        )
        .unwrap();
        let album_id = conn.last_insert_rowid();
        // Путь в другом регистре, чем ключ папки: на Windows это та же папка.
        let lower = dir.to_string_lossy().to_lowercase();
        insert_track(&conn, &format!("{lower}\\track.flac"), album_id, artist_id);

        remove_folder(&conn, folder.id).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "треки папки удаляются независимо от регистра пути");
    }

    #[test]
    fn remove_folder_unknown_id_is_error() {
        let conn = mem_conn();
        assert!(remove_folder(&conn, 9999).is_err());
    }

    #[test]
    fn mark_missing_tracks_flags_only_gone_files() {
        let conn = mem_conn();
        let tmp = std::env::temp_dir().join("mmplayer-missing-test-1.mp3");
        std::fs::write(&tmp, b"fake").unwrap();
        let live_path = tmp.to_str().unwrap().to_string();
        for path in [live_path.clone(), "Z:/точно/нет/такого/файла.mp3".to_string()] {
            conn.execute(
                "INSERT INTO tracks (path, title, artist_id, album_id, format, duration_ms,
                                     added_at, artist_name, album_title)
                 VALUES (?1, 'Трек', NULL, NULL, 'mp3', 1,
                         strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'Артист', 'Альбом')",
                [path],
            )
            .unwrap();
        }
        let marked = mark_missing_tracks(&conn).unwrap();
        assert_eq!(marked, 1, "должен быть помечен только исчезнувший файл");
        let dead: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tracks WHERE available = 0 AND path = 'Z:/точно/нет/такого/файла.mp3'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dead, 1);
        let live: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tracks WHERE available = 1 AND path = ?1",
                [live_path],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(live, 1);
        std::fs::remove_file(&tmp).ok();
    }

    #[test]
    fn fts_update_names_and_ids_stay_consistent() {
        let conn = mem_conn();
        let rt: i64 = conn
            .query_row("PRAGMA recursive_triggers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rt, 1, "recursive_triggers должен быть включён");

        // Шаг 1: вставка трека (как делает upsert_track).
        conn.execute(
            "INSERT INTO tracks (path, title, artist_id, album_id, format, duration_ms,
                                 added_at, artist_name, album_title)
             VALUES ('p', 'Трек', NULL, NULL, 'flac', 1,
                     strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'Артист', 'Альбом')",
            [],
        )
        .unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH '\"Артист\"'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "после вставки");
        conn.execute("INSERT INTO tracks_fts(tracks_fts) VALUES('integrity-check')", [])
            .unwrap();

        // Шаг 2a: изменение ТОЛЬКО artist_name (без artist_id).
        conn.execute(
            "UPDATE tracks SET artist_name = 'Новый артист' WHERE id = 1",
            [],
        )
        .unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH '\"Новый артист\"'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "после смены artist_name");
        conn.execute("INSERT INTO tracks_fts(tracks_fts) VALUES('integrity-check')", [])
            .unwrap();

        // Шаг 2b: установка artist_id = NULL (denorm, без смены имён).
        conn.execute(
            "UPDATE tracks SET artist_id = NULL WHERE id = 1",
            [],
        )
        .unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH '\"Новый артист\"'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "после artist_id = NULL");
        conn.execute("INSERT INTO tracks_fts(tracks_fts) VALUES('integrity-check')", [])
            .unwrap();

        // Шаг 2c: совместное обновление имён и id в одном выражении
        // (как второй upsert) — FTS-индекс должен остаться согласованным
        // (регрессия: вложенный denorm-триггер ломал external content).
        conn.execute(
            "UPDATE tracks SET artist_id = NULL, album_id = NULL,
                               artist_name = 'Третий', album_title = 'Третий альбом'
             WHERE id = 1",
            [],
        )
        .unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH '\"Третий\"'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "после совместного обновления");
        conn.execute("INSERT INTO tracks_fts(tracks_fts) VALUES('integrity-check')", [])
            .unwrap();
        // Старые значения не должны находиться поиском.
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH '\"Новый артист\"'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "старое имя удалено из индекса");
    }

    #[test]
    fn artist_album_genre_deduplication() {
        let conn = mem_conn();
        // SQLite NOCASE сворачивает регистр только ASCII-символов,
        // поэтому дедупликация по регистру проверяется на латинице.
        let a1 = get_or_create_artist(&conn, "Test Artist").unwrap().unwrap();
        let a2 = get_or_create_artist(&conn, "test artist").unwrap().unwrap(); // NOCASE
        assert_eq!(a1, a2);
        assert!(get_or_create_artist(&conn, "   ").unwrap().is_none());

        let al1 = get_or_create_album(&conn, "Album", Some(a1), Some(2000)).unwrap().unwrap();
        let al2 = get_or_create_album(&conn, "Album", Some(a1), None).unwrap().unwrap();
        assert_eq!(al1, al2);
        // Тот же альбом, но другой артист — отдельная запись.
        let a3 = get_or_create_artist(&conn, "Другой").unwrap().unwrap();
        let al3 = get_or_create_album(&conn, "Album", Some(a3), None).unwrap().unwrap();
        assert_ne!(al1, al3);
        // Альбом без артиста.
        let al4 = get_or_create_album(&conn, "Без артиста", None, None).unwrap().unwrap();
        let al5 = get_or_create_album(&conn, "Без артиста", None, None).unwrap().unwrap();
        assert_eq!(al4, al5);

        let g = get_or_create_genres(&conn, &["Rock".into(), "rock".into(), "".into()]).unwrap();
        assert_eq!(g.len(), 1, "жанры дедуплицируются, пустые пропускаются");
    }

    fn record(path: &str) -> TrackRecord {
        TrackRecord {
            path: path.to_string(),
            title: "Трек".into(),
            artist: Some("Артист".into()),
            artists: Vec::new(),
            album_artist: None,
            album: Some("Альбом".into()),
            year: Some(2024),
            disc_number: Some(1),
            track_number: Some(3),
            format: "flac".into(),
            sample_rate: Some(44100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 123_456,
            file_size: 12_345_678,
            mtime_ms: 1_700_000_000_000,
            genres: vec!["Rock".into()],
            rg_track_gain_db: None,
            rg_album_gain_db: None,
            rg_track_peak: None,
            rg_album_peak: None,
        }
    }

    #[test]
    fn upsert_track_insert_then_update_and_fts() {
        let conn = mem_conn();
        let rec = record("C:/music/song.flac");

        // Первая вставка.
        let (aid, cid) = upsert_track(&conn, &rec, None, None).unwrap();
        assert!(cid, "первая вставка должна считаться новой");

        // Повторная вставка того же пути — обновление, а не дубль.
        let (id2, created2) = upsert_track(&conn, &rec, None, None).unwrap();
        assert!(!created2);
        assert_eq!(aid, id2);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);

        // FTS-индекс видит трек (и после обновления тоже).
        let found = search_tracks(&conn, "трек", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Трек");
        assert_eq!(found[0].artist_name, "Артист");

        // Поиск по исполнителю.
        let found = search_tracks(&conn, "артист", 10).unwrap();
        assert_eq!(found.len(), 1);

        // Жанры связаны ровно один раз.
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM track_genres", [], |r| r.get(0))
            .unwrap();
        assert_eq!(links, 1);
    }

    #[test]
    fn upsert_track_updates_denormalized_fields() {
        let conn = mem_conn();
        let mut rec = record("C:/music/song.flac");
        let (_, _) = upsert_track(&conn, &rec, None, None).unwrap();

        rec.artist = Some("Новый артист".into());
        rec.album = Some("Новый альбом".into());
        let (id, _) = upsert_track(&conn, &rec, None, None).unwrap();

        let item = &list_tracks(&conn, 10).unwrap()[0];
        assert_eq!(item.artist_name, "Новый артист");
        assert_eq!(item.album_title, "Новый альбом");

        // FTS отражает новые значения после обновления.
        let found = search_tracks(&conn, "новый артист", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, id);
    }

    #[test]
    fn sanitize_fts_query_quotes_tokens() {
        assert_eq!(sanitize_fts_query("  foo bar  "), "\"foo\" \"bar\"");
        assert_eq!(sanitize_fts_query("ne\"ft\""), "\"neft\"");
        assert_eq!(sanitize_fts_query(""), "");
    }

    /// Минимальная строка трека, валидная для play_events (FK + CHECK format).
    fn insert_playable_track(conn: &Connection, path: &str, duration_ms: i64) -> i64 {
        conn.execute(
            "INSERT INTO tracks (path, title, format, duration_ms, added_at, artist_name, album_title)
             VALUES (?1, 'Трек', 'flac', ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), '', '')",
            rusqlite::params![path, duration_ms],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn open_at_enables_wal_and_busy_timeout() {
        let dir = std::env::temp_dir().join(format!("mmplayer_db_wal_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("wal.db");
        let conn = open_at(&db_path).unwrap();

        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_lowercase(), "wal", "журнал должен быть в WAL-режиме");

        let busy_timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(busy_timeout, 5000, "busy_timeout должен быть 5000 мс");

        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_play_event_appends_and_bumps_counters() {
        let mut conn = mem_conn();
        let track = insert_playable_track(&conn, "C:/music/played.flac", 200_000);

        record_play_event(
            &mut conn,
            PlayEvent {
                track_id: track,
                played_at: 1_700_000_000_000,
                played_ms: 190_000,
                completed: true,
            },
        )
        .unwrap();
        // Partial-переключение (completed=false) — тоже легитимное событие.
        record_play_event(
            &mut conn,
            PlayEvent {
                track_id: track,
                played_at: 1_700_000_100_000,
                played_ms: 45_000,
                completed: false,
            },
        )
        .unwrap();

        let (play_count, total_played_ms): (i64, i64) = conn
            .query_row(
                "SELECT play_count, total_played_ms FROM tracks WHERE id = ?1",
                [track],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(play_count, 2, "одно событие — один бамп play_count");
        assert_eq!(total_played_ms, 235_000, "total_played_ms накапливает played_ms");

        let last_played_at: String = conn
            .query_row("SELECT last_played_at FROM tracks WHERE id = ?1", [track], |row| row.get(0))
            .unwrap();
        assert_eq!(last_played_at, "1700000100000", "played_at пишется как есть (TEXT-аффинность)");

        let (events, completed_rows): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(completed), 0) FROM play_events WHERE track_id = ?1",
                [track],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(events, 2);
        assert_eq!(completed_rows, 1, "completed флаг пишется как 0/1");
    }

    #[test]
    fn record_play_event_rejects_unknown_track_atomically() {
        let mut conn = mem_conn();

        let err = record_play_event(
            &mut conn,
            PlayEvent {
                track_id: 999,
                played_at: 0,
                played_ms: 1_000,
                completed: true,
            },
        );
        assert!(err.is_err(), "FK play_events.track_id должен отклонить неизвестный трек");

        // Транзакция откатилась: строк в журнале нет, агрегаты не тронуты.
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM play_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(events, 0);
    }
    #[test]
    fn cover_path_present_in_list_tracks_and_search_tracks() {
        let conn = mem_conn();
        let rec = record("C:/music/cover.flac");
        let artist_id = get_or_create_artist(&conn, rec.artist.as_deref().unwrap_or("")).unwrap();
        let album_id = get_or_create_album(&conn, rec.album.as_deref().unwrap_or(""), artist_id, rec.year)
            .unwrap()
            .expect("альбом должен быть создан");
        let (_track_id, _) = upsert_track(&conn, &rec, artist_id, Some(album_id)).unwrap();
        let cover_path = "C:/covers/hash.jpg";
        set_album_cover(&conn, album_id, Some(cover_path), Some("hash")).unwrap();

        let listed = list_tracks(&conn, 10).unwrap();
        assert_eq!(listed[0].cover_path, Some(cover_path.to_string()));

        let found = search_tracks(&conn, "трек", 10).unwrap();
        assert_eq!(found[0].cover_path, Some(cover_path.to_string()));
    }

    #[test]
    fn list_playable_tracks_returns_only_available_in_natural_order() {
        let conn = mem_conn();
        let mut r1 = record("C:/music/b.flac");
        r1.artist = Some("Beta".into());
        r1.title = "Second".into();
        let mut r2 = record("C:/music/a.flac");
        r2.artist = Some("Alpha".into());
        r2.title = "First".into();
        let mut r3 = record("C:/music/missing.flac");
        r3.artist = Some("Aaa".into());
        r3.title = "Missing".into();

        let (id1, _) = upsert_track(&conn, &r1, None, None).unwrap();
        let (id2, _) = upsert_track(&conn, &r2, None, None).unwrap();
        let (id3, _) = upsert_track(&conn, &r3, None, None).unwrap();
        conn.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [id3]).unwrap();

        let playable = list_playable_tracks(&conn).unwrap();
        let ids: Vec<i64> = playable.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![id2, id1]);
    }

    #[test]
    fn audio_properties_present_in_list_tracks_and_audio_row() {
        let conn = mem_conn();
        let mut rec = record("C:/music/hires.flac");
        rec.sample_rate = Some(96_000);
        rec.bit_depth = Some(24);
        rec.channels = Some(2);
        let (id, _) = upsert_track(&conn, &rec, None, None).unwrap();

        let listed = list_tracks(&conn, 10).unwrap();
        assert_eq!(listed[0].sample_rate, Some(96_000));
        assert_eq!(listed[0].bit_depth, Some(24));
        assert_eq!(listed[0].channels, Some(2));

        let row = get_track_audio_row(&conn, id).unwrap().unwrap();
        assert_eq!(row.format, "flac");
        assert_eq!(row.sample_rate, Some(96_000));
        assert_eq!(row.bit_depth, Some(24));
        assert_eq!(row.channels, Some(2));
        assert!(get_track_audio_row(&conn, 999_999).unwrap().is_none());
    }

    #[test]
    fn favorites_playlist_seeded_on_init_and_idempotent() {
        let conn = mem_conn();
        let playlists = list_playlists(&conn).unwrap();
        assert_eq!(playlists.len(), 1);
        assert!(playlists[0].is_favorites);
        assert_eq!(playlists[0].name, FAVORITES_PLAYLIST_NAME);
        assert!(playlists[0].track_ids.is_empty());

        let fav_id = playlists[0].id;
        init(&conn).unwrap();
        let playlists_after = list_playlists(&conn).unwrap();
        assert_eq!(playlists_after.len(), 1);
        assert_eq!(playlists_after[0].id, fav_id);
    }

    #[test]
    fn migrate_v2_upgrades_legacy_playlists_table_and_adopts_existing_favorites() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT INTO playlists (name, created_at, updated_at)
            VALUES ('Избранное', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
        )
        .unwrap();

        init(&conn).unwrap();
        let playlists = list_playlists(&conn).unwrap();
        assert_eq!(playlists.len(), 1);
        assert!(playlists[0].is_favorites);
        assert_eq!(playlists[0].name, FAVORITES_PLAYLIST_NAME);
    }

    /// Трек с заданным исполнителем, вставленный напрямую (имитация БД v2
    /// со «склеенными» артистами).
    fn insert_legacy_track(conn: &Connection, path: &str, artist_name: &str) -> i64 {
        let artist_id = get_or_create_artist(conn, artist_name).unwrap();
        let album_id =
            get_or_create_album(conn, "Альбом", artist_id, None).unwrap().unwrap();
        conn.execute(
            "INSERT INTO tracks (path, title, album_id, artist_id, format,
                                 duration_ms, added_at, artist_name, album_title)
             VALUES (?1, 'Трек', ?2, ?3, 'mp3', 1000,
                     strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?4, 'Альбом')",
            rusqlite::params![path, album_id, artist_id, artist_name],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn track_artist_junction(conn: &Connection, track_id: i64) -> Vec<(String, i64)> {
        let mut stmt = conn
            .prepare(
                "SELECT ar.name, ta.position FROM track_artists ta
                 JOIN artists ar ON ar.id = ta.artist_id
                 WHERE ta.track_id = ?1 ORDER BY ta.position",
            )
            .unwrap();
        let rows = stmt.query_map([track_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    fn track_artist_name(conn: &Connection, track_id: i64) -> Option<String> {
        conn.query_row(
            "SELECT ar.name FROM tracks t
             LEFT JOIN artists ar ON ar.id = t.artist_id
             WHERE t.id = ?1",
            [track_id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn migrate_v3_splits_combined_artists_and_sets_primary() {
        let conn = mem_conn();
        // Имитация БД v2: «склеенные» имена исполнителей в треках.
        let exception_track = insert_legacy_track(&conn, "C:/m/ewf.mp3", "Earth, Wind & Fire");
        let collab_track = insert_legacy_track(&conn, "C:/m/collab.mp3", "Alpha, Beta");
        // Исполнитель альбома «Earth, Wind & Fire» защищён и через albums.artist_id.
        assert!(get_or_create_album(&conn, "EWF Live", {
            get_or_create_artist(&conn, "Earth, Wind & Fire").unwrap()
        }, None).unwrap().is_some());

        // Сбрасываем отметку v3 и повторно применяем миграцию.
        conn.execute("DELETE FROM schema_version WHERE version = 3", []).unwrap();
        migrate_v3(&conn).unwrap();

        // Имя-исключение не разбито: один артист, он же основной.
        assert_eq!(
            track_artist_junction(&conn, exception_track),
            vec![("Earth, Wind & Fire".to_string(), 0)]
        );
        assert_eq!(
            track_artist_name(&conn, exception_track).as_deref(),
            Some("Earth, Wind & Fire")
        );

        // Коллаборация: два артиста, основной — первый, «склеенная» запись удалена.
        assert_eq!(
            track_artist_junction(&conn, collab_track),
            vec![("Alpha".to_string(), 0), ("Beta".to_string(), 1)]
        );
        assert_eq!(track_artist_name(&conn, collab_track).as_deref(), Some("Alpha"));

        let leftover: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM artists WHERE name = 'Alpha, Beta')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!leftover, "склеенный артист должен быть удалён как осиротевший");

        // Идемпотентность: повторный вызов ничего не ломает.
        migrate_v3(&conn).unwrap();
        assert_eq!(
            track_artist_junction(&conn, collab_track),
            vec![("Alpha".to_string(), 0), ("Beta".to_string(), 1)]
        );
    }

    #[test]
    fn migrate_v4_backfills_album_artists_from_track_junctions() {
        let conn = mem_conn();
        let alpha_id = get_or_create_artist(&conn, "Alpha").unwrap().unwrap();
        let album_id = get_or_create_album(&conn, "Collab LP", Some(alpha_id), None)
            .unwrap()
            .unwrap();

        let mut t1 = record("C:/music/m1.flac");
        t1.title = "Song One".into();
        t1.artist = Some("Alpha, Beta".into());
        t1.album_artist = Some("Alpha".into());
        t1.track_number = Some(1);
        upsert_track(&conn, &t1, Some(alpha_id), Some(album_id)).unwrap();

        let mut t2 = record("C:/music/m2.flac");
        t2.title = "Song Two".into();
        t2.artist = Some("Alpha, Gamma".into());
        t2.album_artist = Some("Alpha".into());
        t2.track_number = Some(2);
        upsert_track(&conn, &t2, Some(alpha_id), Some(album_id)).unwrap();

        // Имитация БД v3: колонки нет, отметки v4 нет.
        conn.execute("ALTER TABLE albums DROP COLUMN album_artists", []).unwrap();
        conn.execute("DELETE FROM schema_version WHERE version = 4", []).unwrap();

        migrate_v4(&conn).unwrap();

        let items = list_tracks(&conn, 10).unwrap();
        let lp1 = items
            .iter()
            .find(|t| t.path.ends_with("m1.flac"))
            .expect("трек должен найтись");
        assert_eq!(
            lp1.album_artists,
            vec![
                "Alpha".to_string(),
                "Beta".to_string(),
                "Gamma".to_string()
            ]
        );

        // Идемпотентность: повторный вызов не падает и не трогает данные.
        migrate_v4(&conn).unwrap();
    }

    #[test]
    fn artist_split_exceptions_roundtrip_in_settings() {
        let conn = mem_conn();
        assert!(read_artist_split_exceptions(&conn).is_empty());
        write_artist_split_exceptions(&conn, &["Gentil, Feroz & Malo".to_string()])
            .unwrap();
        assert_eq!(
            read_artist_split_exceptions(&conn),
            vec!["Gentil, Feroz & Malo".to_string()]
        );
        write_artist_split_exceptions(&conn, &[]).unwrap();
        assert!(read_artist_split_exceptions(&conn).is_empty());
    }

    #[test]
    fn track_artist_names_ignores_protection_when_album_artist_is_combined() {
        let conn = mem_conn();

        // Теггеры часто пишут в ALBUMARTIST весь склеенный список участников:
        // защита по такому ALBUMARTIST не должна блокировать разделение.
        let mut rec = record("C:/music/4d.flac");
        rec.artist = Some("Bad Computer, Ryan Coss".into());
        rec.album_artist = Some("Bad Computer, Ryan Coss".into());
        assert_eq!(
            track_artist_names(&conn, &rec),
            vec!["Bad Computer".to_string(), "Ryan Coss".to_string()]
        );

        // Дуэт через «&» внутри списка остаётся одним именем, остальное делится.
        let mut duo = record("C:/music/tamada.flac");
        duo.artist = Some("Miyagi & Эндшпиль, Miyagi, Эндшпиль, Al I Bo, Wooshendoo".into());
        duo.album_artist = duo.artist.clone();
        assert_eq!(
            track_artist_names(&conn, &duo),
            vec![
                "Miyagi & Эндшпиль".to_string(),
                "Miyagi".to_string(),
                "Эндшпиль".to_string(),
                "Al I Bo".to_string(),
                "Wooshendoo".to_string(),
            ]
        );
    }

    #[test]
    fn track_artist_names_protects_single_name_album_artist() {
        let conn = mem_conn();
        // Альбомный исполнитель — одно неделимое имя с запятой (пользовательское
        // исключение): запятая внутри него не режется, хвост делится.
        write_artist_split_exceptions(&conn, &["Zud, Ran & Mei".to_string()]).unwrap();
        let mut rec = record("C:/music/guest.flac");
        rec.artist = Some("Zud, Ran & Mei, Guest".into());
        rec.album_artist = Some("Zud, Ran & Mei".into());
        assert_eq!(
            track_artist_names(&conn, &rec),
            vec!["Zud, Ran & Mei".to_string(), "Guest".to_string()]
        );
    }

    #[test]
    fn list_tracks_negative_limit_returns_all_rows() {
        let conn = mem_conn();
        for i in 0..7 {
            upsert_track(&conn, &record(&format!("C:/music/lib{i}.flac")), None, None).unwrap();
        }
        // Отрицательный LIMIT в SQLite = «без ограничения» (используется
        // commands::list_tracks / search_tracks через TRACKS_LIMIT = -1).
        assert_eq!(list_tracks(&conn, -1).unwrap().len(), 7);
        // Положительный лимит по-прежнему ограничивает выборку.
        assert_eq!(list_tracks(&conn, 3).unwrap().len(), 3);
    }

    #[test]
    fn list_tracks_fills_artists_from_junction_and_falls_back_to_artist_name() {
        let conn = mem_conn();
        // Коллаборация через запись трека: junction = [основной, второй].
        let mut collab = record("C:/music/collab.flac");
        collab.artist = Some("Alpha, Beta".into());
        upsert_track(&conn, &collab, None, None).unwrap();
        // Трек без junction-строк (артист отсутствует в artists из-за ручного
        // удаления): fallback на artist_name.
        let mut solo = record("C:/music/solo.flac");
        solo.artist = Some("Solo Artist".into());
        let (solo_id, _) = upsert_track(&conn, &solo, None, None).unwrap();

        // Симуляция трека без junction: убираем связи вручную.
        conn.execute("DELETE FROM track_artists WHERE track_id = ?1", [solo_id])
            .unwrap();

        let items = list_tracks(&conn, 10).unwrap();
        let artists_of = |suffix: &str| -> Vec<String> {
            items
                .iter()
                .find(|t| t.path.ends_with(suffix))
                .map(|t| t.artists.clone())
                .expect("трек должен найтись")
        };
        assert_eq!(artists_of("collab.flac"), vec!["Alpha", "Beta"]);
        assert_eq!(artists_of("solo.flac"), vec!["Solo Artist".to_string()]);
    }

    #[test]
    fn list_tracks_collects_all_album_artists_across_album_tracks() {
        let conn = mem_conn();
        // Совместный альбом: треки с разными наборами артистов —
        // album_artists должен объединить всех участников альбома.
        let alpha_id = get_or_create_artist(&conn, "Alpha")
            .unwrap()
            .unwrap();
        let album_id = get_or_create_album(&conn, "Collab LP", Some(alpha_id), None)
            .unwrap()
            .unwrap();

        let mut t1 = record("C:/music/lp1.flac");
        t1.title = "Song One".into();
        t1.artist = Some("Alpha, Beta".into());
        t1.album_artist = Some("Alpha".into());
        t1.track_number = Some(1);
        upsert_track(&conn, &t1, Some(alpha_id), Some(album_id)).unwrap();

        let mut t2 = record("C:/music/lp2.flac");
        t2.title = "Song Two".into();
        t2.artist = Some("Alpha, Gamma".into());
        t2.album_artist = Some("Alpha".into());
        t2.track_number = Some(2);
        upsert_track(&conn, &t2, Some(alpha_id), Some(album_id)).unwrap();

        // Трек без альбома: album_artists остаётся пустым.
        let mut stray = record("C:/music/stray.flac");
        stray.title = "Stray".into();
        stray.artist = Some("Stray Artist".into());
        upsert_track(&conn, &stray, None, None).unwrap();

        let items = list_tracks(&conn, 10).unwrap();
        let album_artists_of = |suffix: &str| -> Vec<String> {
            items
                .iter()
                .find(|t| t.path.ends_with(suffix))
                .map(|t| t.album_artists.clone())
                .expect("трек должен найтись")
        };
        assert_eq!(
            album_artists_of("lp1.flac"),
            vec!["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()]
        );
        assert_eq!(
            album_artists_of("lp2.flac"),
            vec!["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()]
        );
        assert!(album_artists_of("stray.flac").is_empty());
    }

    #[test]
    fn list_tracks_attaches_genres_from_junction() {
        let conn = mem_conn();
        // Трек с двумя жанрами и трек без жанров.
        let mut tagged = record("C:/music/tagged.flac");
        tagged.genres = vec!["Rock".into(), "Jazz".into(), "rock".into()];
        upsert_track(&conn, &tagged, None, None).unwrap();

        let mut plain = record("C:/music/plain.flac");
        plain.genres = vec![];
        upsert_track(&conn, &plain, None, None).unwrap();

        let items = list_tracks(&conn, 10).unwrap();
        let genres_of = |suffix: &str| -> Vec<String> {
            items
                .iter()
                .find(|t| t.path.ends_with(suffix))
                .map(|t| t.genres.clone())
                .expect("трек должен найтись")
        };
        // «Rock» и «rock» — один жанр (дедуп без учёта регистра);
        // названия упорядочены по алфавиту (NOCASE).
        assert_eq!(genres_of("tagged.flac"), vec!["Jazz".to_string(), "Rock".to_string()]);
        assert!(genres_of("plain.flac").is_empty());

        // Поиск тоже должен возвращать жанры (FTS ищет по title/artist/album).
        let found = search_tracks(&conn, "Трек", 10).unwrap();
        assert!(found.iter().any(|t| t.genres.contains(&"Rock".to_string())));
    }

    #[test]
    fn search_tracks_valid_query_without_matches_is_empty() {
        // Санитизированный запрос (кавычки вокруг слов) валиден для FTS:
        // ничего не найдено → пустая выборка, ошибки нет.
        let conn = mem_conn();
        let mut rec = record("C:/music/x.flac");
        rec.genres = vec!["Ambient".into()];
        upsert_track(&conn, &rec, None, None).unwrap();
        let found = search_tracks(&conn, "\"некорректный AND", 10).unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn search_tracks_invalid_fts_query_returns_error() {
        // Пустая фраза после санитизации (`""`) — синтаксическая ошибка FTS:
        // она пробрасывается наверх, чтобы фронтенд откатился на локальный
        // фильтр вместо «тихого нулевого результата».
        let conn = mem_conn();
        upsert_track(&conn, &record("C:/music/x.flac"), None, None).unwrap();
        assert!(search_tracks(&conn, "\"\"", 10).is_err());
    }

    #[test]
    fn toggle_favorite_track_orders_newest_first_and_filters_unavailable() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, "C:/music/fav1.flac", 180_000);
        let t2 = insert_playable_track(&conn, "C:/music/fav2.flac", 200_000);
        let t3 = insert_playable_track(&conn, "C:/music/fav3.flac", 210_000);

        assert!(toggle_favorite_track(&conn, t1).unwrap());
        assert!(toggle_favorite_track(&conn, t2).unwrap());
        assert!(toggle_favorite_track(&conn, t3).unwrap());

        // Недоступный трек не должен попадать в выдачу.
        conn.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [t2]).unwrap();

        let fav = list_playlists(&conn).unwrap().remove(0);
        assert!(fav.is_favorites);
        assert_eq!(fav.track_ids, vec![t3, t1], "свежедобавленные сверху, недоступные скрыты");

        // Повторный вызов снимает лайк.
        assert!(!toggle_favorite_track(&conn, t3).unwrap());
        let fav_after = list_playlists(&conn).unwrap().remove(0);
        assert_eq!(fav_after.track_ids, vec![t1]);
    }

    #[test]
    fn favorite_albums_toggle_and_order_newest_first() {
        let conn = mem_conn();
        let a1 = get_or_create_album(&conn, "Album One", None, Some(2020))
            .unwrap()
            .unwrap();
        let a2 = get_or_create_album(&conn, "Album Two", None, Some(2021))
            .unwrap()
            .unwrap();

        assert!(toggle_favorite_album(&conn, a1).unwrap());
        assert!(toggle_favorite_album(&conn, a2).unwrap());
        assert_eq!(list_favorite_albums(&conn).unwrap(), vec![a2, a1]);

        assert!(!toggle_favorite_album(&conn, a2).unwrap());
        assert_eq!(list_favorite_albums(&conn).unwrap(), vec![a1]);
    }

    #[test]
    fn user_playlist_crud_and_ordering_after_favorites() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, "C:/music/pl1.flac", 120_000);
        let t2 = insert_playable_track(&conn, "C:/music/pl2.flac", 150_000);

        assert!(create_playlist(&conn, "   ", None).is_err());
        let created = create_playlist(&conn, "В дорогу", Some(t1)).unwrap();
        assert!(!created.is_favorites);
        assert_eq!(created.track_ids, vec![t1]);

        // Повторное добавление не создаёт дубликат.
        assert!(!add_track_to_playlist(&conn, created.id, t1).unwrap());
        assert!(add_track_to_playlist(&conn, created.id, t2).unwrap());

        let all = list_playlists(&conn).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[0].is_favorites, "Избранное всегда идёт первым");
        assert_eq!(all[1].id, created.id);
        assert_eq!(all[1].track_ids, vec![t1, t2]);

        assert!(remove_track_from_playlist(&conn, created.id, t1).unwrap());
        assert!(!remove_track_from_playlist(&conn, created.id, t1).unwrap());
        let all_after = list_playlists(&conn).unwrap();
        assert_eq!(all_after[1].track_ids, vec![t2]);
    }

    #[test]
    fn delete_playlist_removes_user_playlist_and_forbids_favorites() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, "C:/music/dp1.flac", 100_000);
        let created = create_playlist(&conn, "Осеннее", Some(t1)).unwrap();
        let fav_id = list_playlists(&conn).unwrap().remove(0).id;

        // Системный плейлист удалить нельзя.
        let err = delete_playlist(&conn, fav_id).unwrap_err();
        assert!(matches!(err, DbError::InvalidInput(_)), "{err:?}");
        // Несуществующий — NotFound.
        assert!(matches!(delete_playlist(&conn, 999).unwrap_err(), DbError::NotFound(_)));

        // Пользовательский удаляется, треки каскадно.
        assert_eq!(delete_playlist(&conn, created.id).unwrap(), None);
        let rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_tracks WHERE playlist_id = ?1",
                [created.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rows, 0, "треки плейлиста удалены каскадом");
        let names: Vec<String> = list_playlists(&conn)
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, vec![FAVORITES_PLAYLIST_NAME]);
        // Повторное удаление — NotFound.
        assert!(matches!(delete_playlist(&conn, created.id).unwrap_err(), DbError::NotFound(_)));
    }

    #[test]
    fn rename_playlist_validates_and_rejects_duplicates_case_insensitive() {
        let conn = mem_conn();
        let p1 = create_playlist(&conn, "В дорогу", None).unwrap();
        let p2 = create_playlist(&conn, "Alpha", None).unwrap();
        let p3 = create_playlist(&conn, "Beta", None).unwrap();
        let fav_id = list_playlists(&conn).unwrap().remove(0).id;

        assert!(matches!(rename_playlist(&conn, p1.id, "  ").unwrap_err(), DbError::InvalidInput(_)));
        assert!(matches!(rename_playlist(&conn, fav_id, "Другое").unwrap_err(), DbError::InvalidInput(_)));
        assert!(matches!(rename_playlist(&conn, 999, "Нет").unwrap_err(), DbError::NotFound(_)));

        // Дубликат без учёта регистра (ASCII) отклоняется понятной ошибкой.
        let err = rename_playlist(&conn, p3.id, "ALPHA").unwrap_err();
        assert!(matches!(err, DbError::InvalidInput(_)), "{err:?}");

        // Успешное переименование меняет имя, но не системный статус и треки.
        rename_playlist(&conn, p1.id, "Поезд").unwrap();
        let by_id = |id: i64| {
            list_playlists(&conn)
                .unwrap()
                .into_iter()
                .find(|p| p.id == id)
                .unwrap()
        };
        let renamed = by_id(p1.id);
        assert_eq!(renamed.name, "Поезд");
        assert!(!renamed.is_favorites);
        assert_eq!(by_id(p2.id).name, "Alpha");
        assert_eq!(by_id(p3.id).name, "Beta");
        assert_eq!(by_id(fav_id).name, FAVORITES_PLAYLIST_NAME, "Избранное без изменений");

        // Идентичное имя (тот же регистр) — не ошибка.
        rename_playlist(&conn, p1.id, "Поезд").unwrap();
        assert_eq!(by_id(p1.id).name, "Поезд");
    }

    #[test]
    fn playlist_cover_path_set_clear_and_not_found() {
        let conn = mem_conn();
        let p = create_playlist(&conn, "С обложкой", None).unwrap();

        assert!(matches!(
            set_playlist_cover_path(&conn, 999, "C:/x.jpg").unwrap_err(),
            DbError::NotFound(_)
        ));
        assert!(matches!(
            clear_playlist_cover_path(&conn, 999).unwrap_err(),
            DbError::NotFound(_)
        ));

        // Установка возвращает прежний путь (None) и видна в списке.
        assert_eq!(set_playlist_cover_path(&conn, p.id, "C:/covers/pl-a.jpg").unwrap(), None);
        let listed = list_playlists(&conn).unwrap();
        assert_eq!(listed[1].cover_path.as_deref(), Some("C:/covers/pl-a.jpg"));

        // Замена возвращает предыдущий путь.
        assert_eq!(
            set_playlist_cover_path(&conn, p.id, "C:/covers/pl-b.jpg").unwrap().as_deref(),
            Some("C:/covers/pl-a.jpg")
        );

        // Очистка возвращает предыдущий путь; после неё cover_path NULL.
        assert_eq!(
            clear_playlist_cover_path(&conn, p.id).unwrap().as_deref(),
            Some("C:/covers/pl-b.jpg")
        );
        assert_eq!(list_playlists(&conn).unwrap()[1].cover_path, None);
    }

    #[test]
    fn migrate_v5_adds_cover_path_idempotently() {
        let conn = mem_conn();
        // Колонка уже есть после init: миграция ничего не делает и не падает.
        migrate_v5(&conn).unwrap();

        // Имитация БД v4: колонки нет, отметки v5 нет.
        conn.execute("ALTER TABLE playlists DROP COLUMN cover_path", []).unwrap();
        conn.execute("DELETE FROM schema_version WHERE version = 5", []).unwrap();
        migrate_v5(&conn).unwrap();

        let p = create_playlist(&conn, "После миграции", None).unwrap();
        assert_eq!(p.cover_path, None);
        assert_eq!(
            set_playlist_cover_path(&conn, p.id, "C:/covers/mig.jpg").unwrap(),
            None
        );
    }

    #[test]
    fn playlist_export_tracks_follow_positions_and_skip_unavailable() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, "C:/music/e1.flac", 100_000);
        let t2 = insert_playable_track(&conn, "C:/music/e2.mp3", 200_000);
        let t3 = insert_playable_track(&conn, "C:/music/e3.flac", 300_000);
        let created = create_playlist(&conn, "Экспорт", Some(t1)).unwrap();
        add_track_to_playlist(&conn, created.id, t2).unwrap();
        add_track_to_playlist(&conn, created.id, t3).unwrap();
        conn.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [t2]).unwrap();

        let tracks = get_playlist_export_tracks(&conn, created.id).unwrap();
        assert_eq!(tracks.len(), 2, "недоступный трек не экспортируется");
        assert_eq!(tracks[0].path, "C:/music/e1.flac");
        assert_eq!(tracks[1].path, "C:/music/e3.flac");
        assert_eq!(tracks[0].duration_ms, 100_000);
        assert!(!tracks[0].title.is_empty());
    }

    #[test]
    fn import_playlist_matches_paths_case_insensitively_and_counts_skipped() {
        let conn = mem_conn();
        let t1 = insert_playable_track(&conn, "C:/music/one.flac", 1000);
        let t2 = insert_playable_track(&conn, "C:/music/two.mp3", 2000);
        let paths = vec![
            "C:/MUSIC/ONE.FLAC".to_string(), // регистр пути не важен
            "C:/music/two.mp3".to_string(),
            "C:/music/two.mp3".to_string(),  // дубликат: resolved, но в плейлист не повторится
            "C:/missing/x.flac".to_string(), // нет в фонотеке
        ];

        let report = import_playlist_from_paths(&conn, "Импорт", &paths).unwrap();
        assert_eq!(report.resolved, 3);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.playlist.name, "Импорт");
        assert_eq!(report.playlist.track_ids, vec![t1, t2]);

        // Дубликат имени — понятная ошибка валидации.
        let err = import_playlist_from_paths(&conn, "Импорт", &[]).unwrap_err();
        assert!(matches!(err, DbError::InvalidInput(_)), "{err:?}");

        // Несуществующие пути создают плейлист без треков, всё в skipped.
        let report = import_playlist_from_paths(&conn, "Пустой", &paths[3..]).unwrap();
        assert_eq!(report.resolved, 0);
        assert_eq!(report.skipped, 1);
        assert!(report.playlist.track_ids.is_empty());
    }

    #[test]
    fn settings_get_and_set_roundtrip() {
        let conn = mem_conn();
        assert_eq!(get_setting(&conn, "dsp_state").unwrap(), None);

        set_setting(&conn, "dsp_state", r#"{"bypass":false}"#).unwrap();
        assert_eq!(
            get_setting(&conn, "dsp_state").unwrap().as_deref(),
            Some(r#"{"bypass":false}"#)
        );

        set_setting(&conn, "dsp_state", r#"{"bypass":true}"#).unwrap();
        assert_eq!(
            get_setting(&conn, "dsp_state").unwrap().as_deref(),
            Some(r#"{"bypass":true}"#)
        );
    }

    #[test]
    fn playlist_description_create_update_and_migrate_v8() {
        let conn = mem_conn();
        let fav_id = list_playlists(&conn).unwrap()[0].id;

        let created = create_playlist_with_description(
            &conn,
            "Вечерний джаз",
            None,
            "  Спокойные треки для вечера  ",
        )
        .unwrap();
        assert_eq!(created.name, "Вечерний джаз");
        assert_eq!(created.description, "Спокойные треки для вечера");

        let dup = create_playlist_with_description(&conn, "Вечерний джаз", None, "");
        assert!(matches!(dup.unwrap_err(), DbError::InvalidInput(_)));

        let updated = update_playlist(
            &conn,
            created.id,
            "Ночной джаз",
            "Обновлённое описание",
        )
        .unwrap();
        assert_eq!(updated.name, "Ночной джаз");
        assert_eq!(updated.description, "Обновлённое описание");

        let listed = list_playlists(&conn).unwrap();
        let found = listed.iter().find(|p| p.id == created.id).unwrap();
        assert_eq!(found.name, "Ночной джаз");
        assert_eq!(found.description, "Обновлённое описание");

        assert!(matches!(
            update_playlist(&conn, fav_id, "Другое", "описание").unwrap_err(),
            DbError::InvalidInput(_)
        ));
        assert!(matches!(
            update_playlist(&conn, created.id, "   ", "описание").unwrap_err(),
            DbError::InvalidInput(_)
        ));
        assert!(matches!(
            update_playlist(&conn, 9999, "Нет", "").unwrap_err(),
            DbError::NotFound(_)
        ));

        // Проверка идемпотентности migrate_v8 на БД без колонки description.
        conn.execute("ALTER TABLE playlists DROP COLUMN description", []).unwrap();
        conn.execute("DELETE FROM schema_version WHERE version = 8", []).unwrap();
        init(&conn).unwrap();
        let after_mig = list_playlists(&conn).unwrap();
        let after_found = after_mig.iter().find(|p| p.id == created.id).unwrap();
        assert_eq!(after_found.description, "");
    }
}







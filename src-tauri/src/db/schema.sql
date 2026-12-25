-- ============================================================================
-- MMPlayer — схема базы данных (SQLite 3 + FTS5)
-- Версия схемы: 8 (таблица schema_version)
-- ----------------------------------------------------------------------------
-- Назначение: единый инициализирующий скрипт для локальной БД фонотеки.
-- Исполняется Rust-бэкендом (rusqlite) при первом запуске и при миграциях
-- (версии миграций отслеживаются в таблице schema_version).
--
-- Покрывает требования README.md:
--   * Фонотека: треки / альбомы / исполнители / жанры, мгновенный поиск (FTS5)
--   * Статистика прослушиваний: «7 главных альбомов», «Плейлист дня»,
--     «Открытия недели», «3 микса по жанрам»
--   * Снимки автоматических миксов (фиксированный состав на период)
--   * Тексты песен: .lrc / SYLT / USLT / обычный текст (синхронные и статичные)
--   * Опциональные ручные плейлисты
--   * Эквалайзер / DSP-пресеты, настройки, состояние плеера
--   * Папки фонотеки для watcher'а (notify)
--
-- Соглашения:
--   * Все временные метки — TEXT в формате ISO-8601 UTC
--   * Все объекты создаются с IF NOT EXISTS (скрипт идемпотентен)
--   * Флаги — 0/1 с CHECK-ограничениями
-- ============================================================================

PRAGMA foreign_keys = ON;

-- ----------------------------------------------------------------------------
-- Версия схемы (для миграций)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS schema_version (
    version    INTEGER PRIMARY KEY,
    applied_at TEXT NOT NULL
);

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (5, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (6, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (7, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

INSERT OR IGNORE INTO schema_version(version, applied_at)
VALUES (8, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

-- ----------------------------------------------------------------------------
-- Папки фонотеки (мониторятся watcher'ом notify)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS folders (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    path         TEXT    NOT NULL UNIQUE,
    recursive    INTEGER NOT NULL DEFAULT 1 CHECK (recursive IN (0, 1)),
    added_at     TEXT    NOT NULL,
    last_scan_at TEXT
);

-- ----------------------------------------------------------------------------
-- Исполнители
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS artists (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    sort_name TEXT
);

-- ----------------------------------------------------------------------------
-- Альбомы
--   cover_path        — путь к кэшированному изображению обложки
--   cover_source_hash — хэш исходного аудиофайла/обложки (инвалидация кэша)
--   accent_color      — акцентный цвет обложки (для M3 Dynamic Color)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS albums (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    title             TEXT    NOT NULL,
    artist_id         INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    year              INTEGER,
    cover_path        TEXT,
    cover_source_hash TEXT,
    accent_color      INTEGER,
    created_at        TEXT    NOT NULL,
    -- Все исполнители альбома: JSON-массив имён в порядке тега ALBUMARTIST
    -- (TPE2). NULL = не задано (старые записи до миграции/пересканирования).
    album_artists     TEXT,
    UNIQUE (title, artist_id)
);

-- ----------------------------------------------------------------------------
-- Связь трек ↔ исполнители (многие ко многим)
--   Коллаборации из тегов («A, B», «A feat. B»): каждый участник получает свою
--   строку в artists. position — порядок в исходной строке тега (0 = основной).
--   Исходная строка для отображения хранится в tracks.artist_name.
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS track_artists (
    track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (track_id, artist_id)
);

-- ----------------------------------------------------------------------------
-- Жанры
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS genres (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

-- ----------------------------------------------------------------------------
-- Треки
--   format            — flac | mp3 | opus | ogg (нативное декодирование symphonia)
--   duration_ms       — длительность, мс
--   mtime_ms          — время изменения файла (инвалидация при re-index)
--   play_count / total_played_ms / last_played_at — агрегаты для рекомендаций
--   available         — 0, если файл исчез с диска (отложенное удаление)
--   artist_name / album_title — денормализованные колонки для FTS5,
--                               поддерживаются триггерами
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS tracks (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    path            TEXT    NOT NULL UNIQUE,
    title           TEXT    NOT NULL,
    album_id        INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    artist_id       INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    disc_number     INTEGER,
    track_number    INTEGER,
    year            INTEGER,
    format          TEXT    NOT NULL CHECK (format IN ('flac', 'mp3', 'opus', 'ogg')),
    sample_rate     INTEGER,
    bit_depth       INTEGER,
    channels        INTEGER,
    duration_ms     INTEGER NOT NULL,
    file_size       INTEGER,
    mtime_ms        INTEGER,
    rating          INTEGER DEFAULT 0 CHECK (rating BETWEEN 0 AND 5),
    play_count      INTEGER NOT NULL DEFAULT 0,
    total_played_ms INTEGER NOT NULL DEFAULT 0,
    last_played_at  TEXT,
    added_at        TEXT    NOT NULL,
    available       INTEGER NOT NULL DEFAULT 1 CHECK (available IN (0, 1)),
    artist_name     TEXT    NOT NULL DEFAULT '',
    album_title     TEXT    NOT NULL DEFAULT '',
    -- ReplayGain из тегов (v7): NULL, если тегов нет.
    rg_track_gain_db REAL,
    rg_album_gain_db REAL,
    rg_track_peak    REAL,
    rg_album_peak    REAL
);

-- ----------------------------------------------------------------------------
-- Связь трек ↔ жанры (многие ко многим; жанры берутся из метаданных)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS track_genres (
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    genre_id INTEGER NOT NULL REFERENCES genres(id) ON DELETE CASCADE,
    PRIMARY KEY (track_id, genre_id)
);

-- ----------------------------------------------------------------------------
-- Тексты песен (.lrc рядом с файлом, встроенные SYLT/USLT, обычный текст)
--   is_synced — текст синхронизирован по таймкодам (автопрокрутка/подсветка)
--   offset_ms — пользовательское смещение синхронизации
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS lyrics (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id   INTEGER NOT NULL UNIQUE REFERENCES tracks(id) ON DELETE CASCADE,
    source     TEXT    NOT NULL CHECK (source IN ('lrc', 'sylt', 'uslt', 'plain')),
    is_synced  INTEGER NOT NULL DEFAULT 0 CHECK (is_synced IN (0, 1)),
    content    TEXT    NOT NULL,
    offset_ms  INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT    NOT NULL
);

-- ----------------------------------------------------------------------------
-- Плейлисты (включая заготовленный системный плейлист «Избранное»)
--   system_key — системный идентификатор (например, 'favorites'), NULL для ручных
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS playlists (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT NOT NULL DEFAULT '',
    system_key  TEXT UNIQUE,
    -- Пользовательская обложка плейлиста: абсолютный путь к копии изображения
    -- внутри каталога covers (app_data_dir/covers/playlists); NULL — коллаж из треков.
    cover_path  TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS playlist_tracks (
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    added_at    TEXT    NOT NULL,
    UNIQUE (playlist_id, position)
);

-- ----------------------------------------------------------------------------
-- Избранные альбомы
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS favorite_albums (
    album_id INTEGER PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE,
    added_at TEXT NOT NULL
);

-- ----------------------------------------------------------------------------
-- Журнал прослушиваний (события)
--   played_ms — сколько было прослушано в рамках события
--   completed — флаг «дослушано» (важно для «7 главных альбомов»)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS play_events (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    played_at TEXT    NOT NULL,
    played_ms INTEGER NOT NULL,
    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1))
);

-- ----------------------------------------------------------------------------
-- Снимки автоматических миксов (микс дня / открытия недели / миксы по жанрам)
--   Микс собирается один раз за свой период (день UTC или ISO-неделя) и
--   отдаётся из снимка до смены периода, поэтому новые прослушивания,
--   лайки и пересканирование не пересобирают подборку.
--   payload — JSON-сериализованный MixItem (см. db/mixes.rs), включая полный
--   список track_ids; недоступные треки отфильтровываются при выдаче.
--   bucket — номер корзины периода, kind/period — для групповой очистки.
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS mix_snapshots (
    mix_id   TEXT    PRIMARY KEY,
    kind     TEXT    NOT NULL CHECK (kind IN ('daily', 'weekly', 'genre')),
    period   TEXT    NOT NULL CHECK (period IN ('day', 'week')),
    bucket   INTEGER NOT NULL,
    payload  TEXT    NOT NULL,
    built_at TEXT    NOT NULL
);

-- ----------------------------------------------------------------------------
-- Пресеты эквалайзера / DSP
--   bands — JSON-массив усиления полос в дБ (10 полос по умолчанию)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS eq_presets (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    preamp_db  REAL NOT NULL DEFAULT 0,
    bands      TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1))
);

INSERT OR IGNORE INTO eq_presets(name, preamp_db, bands, is_default)
VALUES ('Плоский', 0, '[0,0,0,0,0,0,0,0,0,0]', 1);

-- ----------------------------------------------------------------------------
-- Настройки приложения (key-value)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- ----------------------------------------------------------------------------
-- Состояние плеера (восстановление после перезапуска; ровно одна строка)
--   queue_ids — JSON-массив id треков текущей очереди
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS playback_state (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    track_id       INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    queue_ids      TEXT,
    queue_position INTEGER,
    position_ms    INTEGER NOT NULL DEFAULT 0,
    volume         REAL    NOT NULL DEFAULT 1.0 CHECK (volume BETWEEN 0 AND 1),
    repeat_mode    TEXT    NOT NULL DEFAULT 'off' CHECK (repeat_mode IN ('off', 'all', 'one')),
    shuffle        INTEGER NOT NULL DEFAULT 0 CHECK (shuffle IN (0, 1)),
    updated_at     TEXT    NOT NULL
);

-- ============================================================================
-- Полнотекстовый поиск по фонотеке (FTS5, external content)
-- ============================================================================
CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
    title,
    artist_name,
    album_title,
    content='tracks',
    content_rowid='id'
);

-- Синхронизация FTS-индекса с таблицей tracks
CREATE TRIGGER IF NOT EXISTS tracks_fts_insert
AFTER INSERT ON tracks
BEGIN
    INSERT INTO tracks_fts(rowid, title, artist_name, album_title)
    VALUES (NEW.id, NEW.title, NEW.artist_name, NEW.album_title);
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_delete
AFTER DELETE ON tracks
BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_name, album_title)
    VALUES ('delete', OLD.id, OLD.title, OLD.artist_name, OLD.album_title);
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_update
AFTER UPDATE OF title, artist_name, album_title ON tracks
BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_name, album_title)
    VALUES ('delete', OLD.id, OLD.title, OLD.artist_name, OLD.album_title);
    INSERT INTO tracks_fts(rowid, title, artist_name, album_title)
    VALUES (NEW.id, NEW.title, NEW.artist_name, NEW.album_title);
END;

-- Денормализация: переименование альбома каскадом обновляет треки (и FTS)
CREATE TRIGGER IF NOT EXISTS albums_after_insert_title_sync
AFTER INSERT ON albums
BEGIN
    UPDATE tracks SET album_title = NEW.title WHERE album_id = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS albums_after_update_title_sync
AFTER UPDATE OF title ON albums
BEGIN
    UPDATE tracks SET album_title = NEW.title WHERE album_id = NEW.id;
END;

-- Денормализация: переименование исполнителя каскадом обновляет треки (и FTS)
CREATE TRIGGER IF NOT EXISTS artists_after_insert_name_sync
AFTER INSERT ON artists
BEGIN
    UPDATE tracks SET artist_name = NEW.name WHERE artist_id = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS artists_after_update_name_sync
AFTER UPDATE OF name ON artists
BEGIN
    UPDATE tracks SET artist_name = NEW.name WHERE artist_id = NEW.id;
END;

-- Денормализация при привязке артиста/альбома к треку ПОСЛЕ вставки
-- (UPDATE OF artist_id/album_id) сознательно НЕ реализована триггером:
-- при совместном UPDATE имён и id в одном выражении триггер срабатывает после
-- изменения строки, но до синхронизации FTS-индекса, и его вложенный UPDATE
-- вызывает tracks_fts_update с 'delete' по значениям, которых в индексе ещё
-- нет ("database disk image is malformed").
-- Контракт: денормализованные имена принадлежат писателю — индексатор обязан
-- передавать artist_name/album_title вместе с artist_id/album_id в самом
-- INSERT/UPDATE (см. upsert_track). Переименования/удаления артистов и
-- альбомов синхронизируют каскадные триггеры выше.
CREATE TRIGGER IF NOT EXISTS artists_after_delete_name_sync
AFTER DELETE ON artists
BEGIN
    UPDATE tracks SET artist_name = '' WHERE artist_id IS NULL AND artist_name = OLD.name;
END;

-- Очистка денормализации при удалении альбома (FK устанавливает album_id = NULL)
CREATE TRIGGER IF NOT EXISTS albums_after_delete_title_sync
AFTER DELETE ON albums
BEGIN
    UPDATE tracks SET album_title = '' WHERE album_id IS NULL AND album_title = OLD.title;
END;

-- ============================================================================
-- Индексы для горячих запросов
-- ============================================================================
CREATE INDEX IF NOT EXISTS idx_tracks_album_id        ON tracks(album_id);
CREATE INDEX IF NOT EXISTS idx_tracks_artist_id       ON tracks(artist_id);
CREATE INDEX IF NOT EXISTS idx_tracks_play_count      ON tracks(play_count);
CREATE INDEX IF NOT EXISTS idx_tracks_last_played_at  ON tracks(last_played_at);
CREATE INDEX IF NOT EXISTS idx_tracks_added_at        ON tracks(added_at);
CREATE INDEX IF NOT EXISTS idx_track_genres_genre_id  ON track_genres(genre_id);
CREATE INDEX IF NOT EXISTS idx_track_artists_artist_id ON track_artists(artist_id);
CREATE INDEX IF NOT EXISTS idx_play_events_track_id   ON play_events(track_id);
CREATE INDEX IF NOT EXISTS idx_play_events_played_at  ON play_events(played_at);
CREATE INDEX IF NOT EXISTS idx_albums_artist_id       ON albums(artist_id);
CREATE INDEX IF NOT EXISTS idx_playlist_tracks_track  ON playlist_tracks(track_id);
CREATE INDEX IF NOT EXISTS idx_favorite_albums_added  ON favorite_albums(added_at);

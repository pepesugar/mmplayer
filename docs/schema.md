# Схема базы данных MMPlayer

- **Файл:** [`src-tauri/src/db/schema.sql`](../src-tauri/src/db/schema.sql)
- **Движок:** SQLite 3 с расширением **FTS5**
- **Версия схемы:** 8 (см. таблицу `schema_version`)
- **Применение:** скрипт исполняется Rust-бэкендом (`rusqlite`) при первом запуске; идемпотентен — все объекты создаются с `IF NOT EXISTS`.

## Соглашения

| Правило | Значение |
|---|---|
| Временные метки | `TEXT` в формате ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SS.mmmZ`) |
| Флаги | `0/1` с `CHECK`-ограничениями |
| Внешние ключи | `PRAGMA foreign_keys = ON` |
| Версии миграций | таблица `schema_version` |

## Обзор сущностей

```
folders                     Фонотека: каталоги под наблюдением watcher'а
artists ──< albums          Исполнители и альбомы
tracks                      Треки (агрегаты прослушиваний + денормализация для FTS)
track_genres >── genres     Жанры (многие ко многим)
lyrics                      Тексты песен (.lrc / SYLT / USLT / plain)
playlists ──< playlist_tracks   Ручные плейлисты (опционально)
play_events                 Журнал прослушиваний (события)
mix_snapshots               Снимки автоматических миксов (фиксированный состав на период)
eq_presets                  Пресеты эквалайзера / DSP
settings                    Настройки приложения (key-value)
playback_state              Состояние плеера (ровно одна строка, id = 1)
tracks_fts                  Полнотекстовый индекс (FTS5, external content)
```

## Таблицы

### `schema_version`
Версии применённых миграций: `version` (PK), `applied_at`. Стартовая запись `1` вставляется через `INSERT OR IGNORE`.

### `folders`
Каталоги фонотеки, мониторимые `notify`-watcher'ом: `path` (UNIQUE), `recursive` (0/1), `added_at`, `last_scan_at`.

### `artists`
`name` (UNIQUE, COLLATE NOCASE), `sort_name`.

### `albums`
`title` + `artist_id` (UNIQUE вместе; FK → artists, `ON DELETE SET NULL`), `year`, кэш обложки: `cover_path`, `cover_source_hash` (инвалидация кэша), `accent_color` (для M3 Dynamic Color), `created_at`.
- `album_artists` (v4): `TEXT` с JSON-массивом всех исполнителей альбома в порядке тега `Album Artist`/TPE2 (например `["ROSÉ","Bruno Mars"]`); `NULL` — для сольных альбомов. Источник истины — тег альбома, поэтому у альбома с гостевыми треками (feat.) отображается только основной исполнитель. Заполняется индексатором при сканировании; миграция v4 делает best-effort backfill упорядоченным union исполнителей треков через `track_artists`.

### `genres`
`name` (UNIQUE, COLLATE NOCASE).

### `tracks`
Ключевые поля:
- Связи: `album_id`, `artist_id` (FK, `ON DELETE SET NULL` — удаление записи не затрагивает треки).
- Метаданные: `title`, `disc_number`, `track_number`, `year`, `format` (`flac|mp3|opus|ogg`), `sample_rate`, `bit_depth`, `channels`, `duration_ms` (NOT NULL), `file_size`, `mtime_ms` (инвалидация при re-index).
- Статистика прослушиваний (основа рекомендаций — «7 главных альбомов», «Плейлист дня», «Открытия недели», «3 микса по жанрам»): `play_count`, `total_played_ms`, `last_played_at`.
- `rating` (0–5), `added_at`, `available` (0 — файл исчез с диска, отложенное удаление).
- Денормализация для FTS5: `artist_name`, `album_title` (`NOT NULL DEFAULT ''`) — поддерживаются триггерами (см. ниже).

### `track_genres`
Связь трек ↔ жанр: PK (`track_id`, `genre_id`), оба FK с `ON DELETE CASCADE`.

### `track_artists` (v3)
Связь трек ↔ исполнители (многие ко многим; коллаборации из тегов «A, B», «A feat. B»):
PK (`track_id`, `artist_id`), оба FK с `ON DELETE CASCADE`, `position` — порядок в
исходной строке тега (0 = основной исполнитель, он же `tracks.artist_id`).
Исходная строка для отображения хранится в `tracks.artist_name`. Миграция v3
разбивает ранее «склеенные» имена (`tracks.artist_name`) с той же логикой защиты,
что и индексатор: встроенный список исключений (Earth, Wind & Fire, Tyler, The
Creator, ...) + пользовательский (settings `artist_split_exceptions`, JSON-массив)
+ защита по исполнителям альбомов.

### `lyrics`
`track_id` (UNIQUE, FK CASCADE), `source` (`lrc|sylt|uslt|plain`), `is_synced` (0/1 — синхронный текст с автопрокруткой), `content`, `offset_ms` (пользовательское смещение), `updated_at`.

### `playlists`, `playlist_tracks`
Ручные плейлисты (опциональный сценарий): `playlists.name` (UNIQUE NOCASE), `playlist_tracks` — позиция в очереди с `UNIQUE (playlist_id, position)`, оба FK CASCADE.
- `cover_path` (v5): `TEXT` — пользовательская обложка плейлиста, абсолютный путь к копии изображения внутри каталога `covers/playlists` (файл `pl-{id}-{hash}.{ext}` создаётся командой `set_playlist_cover`); `NULL` — обложка-коллаж из треков плейлиста. Системный плейлист «Избранное» (`system_key = 'favorites'`) защищён от удаления, переименования и смены обложки; его обложка с сердцем генерируется на фронте (`makeFavoritesCover`).
- `description` (v8): `TEXT NOT NULL DEFAULT ''` — пользовательское описание плейлиста (задаётся при создании и редактировании через `create_playlist` / `update_playlist`).

### `play_events`
Журнал прослушиваний: `track_id` (FK CASCADE), `played_at`, `played_ms`, `completed` (0/1 — флаг «дослушано», важен для «7 главных альбомов»).

### `mix_snapshots` (v6)
Снимки автоматических миксов: `mix_id` (PK — `mix-daily`, `mix-weekly`, `mix-genre-{id}`, `mix-artist-{id}`), `kind` (`daily|weekly|genre`), `period` (`day|week`), `bucket` (номер корзины периода: день UTC для `day`, ISO-неделя для `week`), `payload` (JSON `MixItem` с полным списком `track_ids`), `built_at`.
Микс собирается один раз за свой период и дальше отдаётся из снимка, поэтому новые прослушивания, лайки, пересканирование и перезапуски не пересобирают подборку. Снимки прошлых периодов удаляются при следующем обращении (`get_mixes`). Недоступные треки отфильтровываются при выдаче, но остаются в `payload` и возвращаются, если файл снова станет доступен в пределах периода. Полный сброс фонотеки очищает таблицу.

### `eq_presets`
Пресеты эквалайзера: `name` (UNIQUE NOCASE), `preamp_db` (REAL), `bands` (JSON-массив усиления полос в дБ, 10 полос), `is_default` (0/1). Стартовый пресет «Плоский» (0 дБ во всех полосах).

### `settings`
Настройки приложения: `key` (PK) → `value`.

### `playback_state`
Восстановление плеера после перезапуска; ровно одна строка (`CHECK (id = 1)`): текущий `track_id`, очередь `queue_ids` (JSON-массив id), `queue_position`, `position_ms`, `volume` (0–1), `repeat_mode` (`off|all|one`), `shuffle` (0/1), `updated_at`.

## Полнотекстовый поиск (FTS5)

`tracks_fts` — external-content таблица над `tracks` (`content='tracks'`, `content_rowid='id'`), индексирует `title`, `artist_name`, `album_title`. Поиск мгновенный на 5000+ треках без дублирования данных.

Синхронизация через триггеры (всего 10):
- `tracks_fts_insert` / `tracks_fts_delete` — вставка/удаление записей индекса;
- `tracks_fts_update` — обновление при изменении `title`, `artist_name`, `album_title`.

Каскадная денормализация (заведение/переименование сущностей автоматически обновляет треки, а через них — FTS-индекс):
- `albums_after_insert_title_sync`, `albums_after_update_title_sync`;
- `artists_after_insert_name_sync`, `artists_after_update_name_sync`;
- `artists_after_delete_name_sync`, `albums_after_delete_title_sync` — очистка денормализованных полей при удалении артиста/альбома (FK устанавливает `NULL`);
- `tracks_after_update_denorm` не используется: денормализованные `artist_name`/`album_title` передаёт писатель в каждом `INSERT`/`UPDATE` трека, триггер на пересчёт при смене `artist_id`/`album_id` отсутствует.

**Контракт индексатора:** денормализованные `artist_name` и `album_title` принадлежат писателю (writer) и передаются в **каждом** `INSERT INTO tracks` и `UPDATE tracks` — в том числе при изменении `artist_id`/`album_id`. Триггера, который автоматически пересчитывал бы эти поля после смены связи, **нет**. Переименование и удаление артистов/альбомов синхронизируются каскадными триггерами, перечисленными выше.

## Индексы (горячие запросы)

| Индекс | Назначение |
|---|---|
| `idx_tracks_album_id`, `idx_tracks_artist_id` | Навигация по альбому/исполнителю |
| `idx_tracks_play_count`, `idx_tracks_last_played_at`, `idx_tracks_added_at` | Рекомендации и «Открытия недели» |
| `idx_track_genres_genre_id` | Выборка треков жанра (миксы) |
| `idx_play_events_track_id`, `idx_play_events_played_at` | Журнал прослушиваний |
| `idx_albums_artist_id` | Альбомы исполнителя |
| `idx_playlist_tracks_track` | Плейлисты, содержащие трек |

## Примеры запросов рекомендаций

```sql
-- Открытия недели: ни разу не проигрывались или давно не включались
SELECT * FROM tracks
WHERE play_count = 0
   OR last_played_at IS NULL
   OR last_played_at < datetime('now', '-14 days')
ORDER BY random() LIMIT 20;

-- Кандидаты «7 главных альбомов» за последние 30 дней
SELECT t.album_id,
       SUM(p.completed) AS finishes,
       SUM(p.played_ms) AS total_ms
FROM play_events p
JOIN tracks t ON t.id = p.track_id
WHERE p.played_at >= datetime('now', '-30 days') AND t.album_id IS NOT NULL
GROUP BY t.album_id
ORDER BY finishes DESC, total_ms DESC;
```

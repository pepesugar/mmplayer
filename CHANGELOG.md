# Changelog

Все значимые изменения проекта MMPlayer документируются в этом файле.

## 1.0.0 — 2026-11-28

### Добавлено
- Индексирование фонотеки: сканирование папок (FLAC/MP3/Opus/OGG), парсинг тегов lofty, пропуск неизменённых файлов (mtime+размер+available), перевод исчезнувших файлов в available=0, события прогресса 'scan-progress'.
- Бэкенд-модули src-tauri/src/{db,indexer,commands,state}: SQLite+FTS5 (rusqlite), FTS-поиск с санитизацией запроса, команды list_folders/add_folder/remove_folder/scan_folder/list_tracks/search_tracks/library_stats.
- Фронтенд: типизированный слой src/lib/{types.ts,api.ts}, страница фонотеки (таблица треков + FTS-поиск с debounce 300ms) и страница настроек (управление папками, добавление через диалог ОС, прогресс сканирования).

### Изменено
- Схема БД 0.1.0 → 1.0.0: удалён триггер tracks_after_update_denorm (портил FTS5 external-content индекс), денормализованные поля передаются писателем в INSERT/UPDATE, PRAGMA recursive_triggers=ON в db::init.
- Версия проекта 0.1.0 → 1.0.0 (package.json, src-tauri/Cargo.toml, src-tauri/tauri.conf.json, шапка schema.sql).

## 0.1.0 — 2026-11-27

### Добавлено
- Создан проект MMPlayer: десктопный аудиоплеер для локальных фонотек (Windows 11, Tauri v2 + Rust, Svelte 5 + TypeScript).
- Добавлена схема БД (`src-tauri/src/db/schema.sql`): SQLite 3 + FTS5, таблицы библиотеки (треки, альбомы, исполнители, жанры), статистика прослушиваний для автоматических рекомендаций, тексты песен, ручные плейлисты, пресеты эквалайзера, настройки и состояние плеера.
- Документация схемы БД: [docs/schema.md](docs/schema.md).

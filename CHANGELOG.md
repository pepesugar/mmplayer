# Changelog

Все значимые изменения проекта MMPlayer документируются в этом файле.

## 2.1.0 — 2026-11-29

### Добавлено
- Реализован интерфейс фонотеки и плеера по дизайн-системе **Material Design 3** с динамической HCT-палитрой (`@material/material-color-utilities`) и локальным шрифтом `Material Symbols Rounded` (`static/fonts/material-symbols-rounded.woff2`).
- Базовый каркас приложения: `Header` (Домой + глобальный поиск), сворачиваемый `Sidebar` («Вперемешку», разделы фонотеки, «Настройки») и нижний `MiniPlayer`.
- Экраны фонотеки: `HomeView` («Миксы», «Плейлисты», «Недавно добавлено» — до 7 последних альбомов), `TracksView` с виртуализацией (`@tanstack/svelte-virtual`), сортировкой по колонкам и переключением вида «Карточки / Список», `AlbumsView` и `ArtistsView`.
- Единая система модальных окон (`ModalHost`) без наслаивания со стеком переходов (`arrow_back`) и закрытием по `Esc`/клику по scrim: модалка релиза (`08`), профиль артиста с вкладками «Треки / Альбомы» (`09`/`10`), настройки «Темы / Хранилище» (`05`/`06`).
- Полноэкранный плеер (`FullscreenPlayer`) с синхронизированным текстом песен (автопрокрутка, перемотка по клику, скрытие текста) и всплывающая «Аудио панель» (`AudioPanel`: Crossfade, 10-полосный эквалайзер, Preamp, Bypass и Reset).
- Добавлены юнит-тесты (`vitest`) для утилит, генератора M3-токенов и сторов (`modal`, `dsp`, `library`).

## 2.0.0 — 2026-11-28

### Добавлено
- Движок воспроизведения: декодирование FLAC/MP3/OGG Vorbis/Opus (symphonia 0.6.1 + symphonia-opus 0.1.3) в f32 PCM, ресемплинг rubato 5.1.0 (bypass при совпадении частот), очередь с repeat off/all/one, детерминированным shuffle и prev-порогом 3с, ленивый WASAPI-вывод cpal 0.18.2, DSP bypass-тракт (точка подключения будущего EQ).
- Бэкенд-модули src-tauri/src/audio/{ring,decoder,resampler,queue,player} и src-tauri/src/dsp: собственный lock-free SPSC ring buffer (валидирован reviewer'ом), линейный volume 0..1 с ramp 10мс, seek с quiesce, EOS-переход, watermark-инвалидация устаревших событий.
- 13 новых Tauri-команд плеера (play_tracks, play_track, enqueue, pause, resume, stop, next_track, previous_track, seek, set_volume, set_shuffle, set_repeat, player_state) и 5 событий (playback-progress, track-started, track-ended, player-state, track-error).
- БД: началась запись play_events и счётчиков треков (WAL, busy_timeout); schema.sql не менялся — версия схемы остаётся 1.0.0.

### Изменено
- Версия проекта 1.0.0 → 2.0.0 (package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/tauri.conf.json).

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

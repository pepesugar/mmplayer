# Changelog

Все значимые изменения проекта MMPlayer документируются в этом файле.

## 2.2.0 — 2026-11-30

### Добавлено
- Чтение тегов, обложек и текстов песен для отображения в плеере.
- Бэкенд: извлечение встроенных обложек через `lofty` с дисковым кэшем в `app_data_dir/covers`; fallback на файлы `cover.jpg` / `folder.jpg` / `front.jpg` / `albumart.jpg` (копируются в кэш, итоговый путь всегда внутри кэша); инвалидация кэша по хэшу источника (путь + `mtime`); backfill обложек для альбомов без `cover_path` при повторном скане без изменения файлов.
- Модуль `lyrics`: парсер `.lrc` (несколько меток на строку, сортировка, тег `[offset]` нормализуется в таймкоды строк), встроенные `SYLT` (мс) и `USLT` через `lofty`, обычный текст как fallback; write-through кэш в таблицу `lyrics`.
- Новая команда `get_track_lyrics`: при недоступном файле-источнике отдаёт текст из кэша БД.
- `TrackItem.cover_path` через `LEFT JOIN albums` в `list_tracks` и `search_tracks`.
- Фронтенд: реальные обложки через asset-протокол (`assetProtocol enable` + scope `$APPDATA/**/*`, Cargo-фича `protocol-asset`, резолвер `convertFileSrc`) с процедурной SVG-заглушкой как fallback; для альбома побеждает первая найденная обложка; `TrackLyrics.offsetMs` — информационное поле.

### Изменено
- Версия проекта 2.0.0 → 2.2.0 (package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/tauri.conf.json).

## 2.1.0 — 2026-11-29

### Добавлено
- Реализован интерфейс фонотеки и плеера по дизайн-системе **Material Design 3** с динамической HCT-палитрой (`@material/material-color-utilities`) и локальным шрифтом `Material Symbols Rounded` (`static/fonts/material-symbols-rounded.woff2`).
- Базовый каркас приложения: `Header` (Домой + глобальный поиск), сворачиваемый `Sidebar` («Вперемешку», разделы фонотеки, «Настройки») и нижний `MiniPlayer`.
- Экраны фонотеки: `HomeView` («Миксы», «Плейлисты», «Недавно добавлено» — до 7 последних альбомов), `TracksView` с виртуализацией (`@tanstack/svelte-virtual`), сортировкой по колонкам и переключением вида «Карточки / Список», `AlbumsView` и `ArtistsView`.
- Единая система модальных окон (`ModalHost`) без наслаивания со стеком переходов (`arrow_back`) и закрытием по `Esc`/клику по scrim: модалка релиза (`08`), профиль артиста с вкладками «Треки / Альбомы» (`09`/`10`), настройки «Темы / Хранилище» (`05`/`06`).
- Полноэкранный плеер (`FullscreenPlayer`) переработан в масштабный полноэкранный layout в духе десктопного Tidal (двухколоночная сетка `1fr 1fr` без `max-width`, обложка `min(52vh, 42vw)`, крупный текст с левым выравниванием и CSS `mask-image`, широкий трёхзонный нижний бар) + всплывающая «Аудио панель» (`AudioPanel`: Crossfade, 10-полосный эквалайзер, Preamp, Bypass и Reset).
- Привязан Rust-бэкенд индексирования и воспроизведения к M3-интерфейсу: `libraryStore` работает с `list_folders`, `add_folder`, `remove_folder`, `scan_folder`, `list_tracks`, `search_tracks` (FTS5 с debounce 200 мс) и событием `scan-progress` (индикатор прогресса и сводка в «Настройки → Хранилище»); `playerStore` работает с 13 командами плеера и 5 событиями (`playback-progress`, `track-started`, `track-ended`, `player-state`, `track-error`) с отображением ошибок декодирования.
- Визуальная полировка в эстетике нативного десктопного Flutter Material Design 3: 4-уровневая тональная глубина (`#0D0F12` → `#13161B` остров → `#191D24` карточки с обводкой → `#222730` элементы), многослойные геометрические обложки авто-миксов, акцентные M3-кнопки Play/Pause, компактный ползунок прогресса и высококонтрастные M3 Segmented Buttons («Карточки / Список», «Треки / Альбомы», «Цвет темы»).
- Заданы минимальные размеры окна приложения (`960×620`, старт `1180×760`) в `src-tauri/tauri.conf.json`, добавлен переключатель охвата динамического цвета («Только акценты» / «Вся тема») в настройках тем и исправлено точное центрирование нулевой линии `0 дБ` в эквалайзере `AudioPanel`.
- Добавлен маппер `src/lib/api/libraryMapper.ts` (группировка треков SQLite в альбомы, исполнителей и динамические миксы) и юнит-тесты (`vitest`) для утилит, генератора M3-токенов, маппера и сторов (`modal`, `dsp`, `library`).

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

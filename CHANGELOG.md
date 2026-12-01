# Changelog

Все значимые изменения проекта MMPlayer документируются в этом файле.

## 5.0.0 — 2026-12-01

### Добавлено
- **Разделение исполнителей коллабораций (схема БД v3, ветка `feat/multi-artist-split`):**
  - Новая таблица `track_artists` (junction трек ↔ исполнители: PK `(track_id, artist_id)`, `position` — порядок в строке тега, FK с `ON DELETE CASCADE`): совместные треки («A, B», «A feat. B») приписываются всем участникам, а не «склеенному» исполнителю. Исходная строка тега сохраняется в денормализации `tracks.artist_name` для отображения.
  - Автоматическая миграция v2 → v3 без пересканирования: разбирает ранее «склеенные» имена из `tracks.artist_name` (та же логика защиты, что и индексатор), перепривязывает основные артисты треков и альбомов, удаляет осиротевшие «склеенные» записи.
  - Модуль `src-tauri/src/indexer/artist_split.rs` — чистый разделитель строк исполнителей с защитой имён: встроенные исключения (Earth, Wind & Fire, Tyler, The Creator, Crosby, Stills, Nash & Young и др.), пользовательский список из `settings` (`artist_split_exceptions`, JSON), защита по значению `Album Artist` и по следующей части «The …». Разделители: `;`, `/` с пробелами, `feat./ft./featuring/vs./x`; `&` и одиночный `/` без пробелов не разделяют (Simon & Garfunkel, AC/DC). Нативные многозначные теги (TPE1 из нескольких значений / `\0`-разделённые ID3v2) не режутся.
  - `TrackItem.artists` (junction, position 0 = основной) в `list_tracks`/`search_tracks` и TS-типе `TrackItem`.
  - UI (`libraryMapper.ts`): треки и альбомы регистрируются под каждым артистом коллаборации; сущность «склеенного» имени больше не создаётся, основной артист — junction position 0, на строке трека отображается полная строка тега.
  - Подборки (`db/mixes.rs`) — junction-осведомлённые: seed-артисты «Плейлиста дня» и совпадение по исполнителю через `EXISTS` по `track_artists`, пул исполнителей и треки «микса по исполнителю» учитывают участников коллабораций.
  - Настройки: Tauri-команды `get_artist_split_exceptions` / `set_artist_split_exceptions` (нормализация: trim, удаление пустых и дублей без учёта регистра) и редактор исключений во вкладке «Хранилище» настроек. Изменения применяются к новым трекам при сканировании.

### Изменено
- Версия проекта 4.3.0 → 5.0.0 (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`), схема БД 2 → 3 (`docs/schema.md`).

## 4.3.0 — 2026-12-01

### Исправлено
- **Критический баг зависания воспроизведения после окончания альбома или сингла (`src-tauri/src/audio/queue.rs`, `player.rs`, `commands.rs`, `src/lib/stores/player.svelte.ts`, `src/lib/types/index.ts`):**
  - Причина: после естественного EOS последнего трека (`finish_queue`) декодер закрывался (`decoder = None`), состояние переходило в `Stopped`, но очередь и отображаемый трек оставались прежними; последующие команды `Resume`, `Seek` и `Prev` (на сингле) молча возвращались без действия, из-за чего трек невозможно было запустить или перемотать до переключения на другой альбом.
  - Исправление: добавлен `PlayerQueue::restart_or_start()`; `handle_resume()` при `Stopped` перезапускает текущий (или первый) трек; `handle_seek()` при `Stopped` заново открывает трек на паузе на выбранной позиции (`begin_track_paused_at`) без сброса watermark (событие `TrackEnded` прошлого прослушивания не теряется); `handle_prev()` учитывает финальную позицию из snapshot (без дублирования partial-событий); событие `track-started` передаёт `positionMs` и `durationMs`, а в mock-режиме `togglePlayPause()` сбрасывает позицию при старте с конца трека.
- **Цвет слов текста песни в светлой теме (`FullscreenPlayer.svelte`):**
  - В активной строке синхронизированного текста заменён хардкод `#ffffff` на токен `var(--md-sys-color-on-surface)`, обеспечивающий читаемый контраст как в тёмной, так и в светлой теме.
- **Двойное переключение цвета темы при смене трека (`theme.svelte.ts`):**
  - В `ThemeStore.setSeedFromCover` убрано преждевременное применение промежуточного `fallback`-цвета до завершения асинхронного извлечения акцента из реальной обложки — палитра теперь переключается ровно один раз напрямую на цвет обложки нового альбома.

### Добавлено
- **Коллаж-обложки из 4 первых треков для пользовательских плейлистов (`types/index.ts`, `libraryMapper.ts`, `library.svelte.ts`, `HomeView.svelte`):**
  - Добавлены `Playlist.coverUrls` и хелпер `resolvePlaylistCover` на базе `collectCollageCovers(..., 4)` (та же сетка 2×2 / 1+2 / 2 / 1, что у миксов) с автоматическим пересчётом при создании плейлиста, добавлении и удалении треков. Системный плейлист «Избранное» сохранил фирменную обложку с сердцем.
- **Удаление треков из плейлистов (`library.svelte.ts`, `ReleaseModalContent.svelte`):**
  - Добавлен метод `LibraryStore.removeTrackFromPlaylist` с оптимистичным обновлением, пересчётом коллаж-обложки и откатом при ошибке Tauri-команды `remove_track_from_playlist`.
  - В строках треков пользовательских плейлистов рядом с сердечком и плюсом добавлена кнопка удаления (`delete`).
- **Плавающая кнопка перехода к текущему треку во вкладке «Треки» (`TracksView.svelte`, `virtualTracks.ts`):**
  - По макету `track-button.png` добавлена плавающая M3-кнопка «Перейти к текущ.» в правом нижнем углу вкладки «Треки» (для режима списка и карточек), показывающая направление прокрутки (`arrow_upward` / `arrow_downward`), когда играющий трек скрыт за пределами области просмотра, и плавно прокручивающая к нему по нажатию.
- **Контекстное меню трека по ПКМ и отключение стандартного меню браузера (`trackMenu.svelte.ts`, `TrackContextMenu.svelte`, `MediaCard.svelte`, `TracksView.svelte`, `ReleaseModalContent.svelte`, `ArtistModalContent.svelte`, `HomeView.svelte`, `QueuePanel.svelte`, `+page.svelte`, `+layout.svelte`):**
  - Вынесен глобальный стор `trackMenuStore` и оверлей `TrackContextMenu.svelte`, открывающийся по ПКМ и кнопке троеточия (`...`) с тем же набором действий (плюс «Удалить из плейлиста» внутри пользовательского плейлиста) и защитой от выхода за границы экрана.
  - В `+layout.svelte` подавлено стандартное контекстное меню браузера WebView2 везде, кроме текстовых полей ввода.

### Изменено
- Версия проекта 4.2.0 → 4.3.0 (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`).

### Тесты
- Rust: добавлены 4 юнит-теста в `src-tauri/src/audio/queue.rs` и `src-tauri/src/audio/player.rs` (`restart_or_start`, `resume` после EOS, `seek` + `resume` после EOS с проверкой доставки `TrackEnded`, `prev` после завершения сингла).
- Frontend (Vitest): добавлены тесты в `player.test.ts`, `theme.test.ts`, `libraryMapper.test.ts`, `library.test.ts`, `virtualTracks.test.ts` и новый набор `src/lib/stores/trackMenu.test.ts`.

## 4.2.0 — 2026-11-30

### Добавлено
- **10-полосный графический эквалайзер (DSP-пайплайн в Rust + интеграция с аудиопанелью):**
  - **`src-tauri/src/dsp/mod.rs`:** реализован real-time DSP-пайплайн на базе 10 октавных Biquad IIR-фильтров (`Peaking EQ`, Audio EQ Cookbook, $Q = \sqrt{2}$, частоты `32, 64, 125, 250, 500, 1k, 2k, 4k, 8k, 16k` Гц, диапазон `±12 дБ`) в форме Direct Form II Transposed с внутренней арифметикой `f64` (высокая точность на низких частотах 32–64 Гц, защита от denormal-чисел и частоты Найквиста).
  - **Preamp, Crossfade и честный Bypass:** предусиление `±12 дБ` с плавным 10-мс сглаживанием (без щелчков); полноценный equal-power плавный переход (`Crossfade`, `0..12` сек, кривая $\cos/\sin$) между треками в `PlayerWorker` с наложением декодеров (используя `Preloader` без паузы аудиопотока); при включённом `Bypass` буфер проходит байт-в-байт без изменений; lock-free передача параметров между UI и аудио-колбэком `cpal` через атомики и счётчик `generation` без блокировок и аллокаций; сброс состояний фильтров на `seek`/`stop`/смене трека.
  - **Персистентность и IPC (`db/mod.rs`, `audio/player.rs`, `commands.rs`, `lib.rs`):** добавлены хелперы `get_setting`/`set_setting` для таблицы `settings` (без изменения схемы БД), Tauri-команды `get_dsp_state` и `set_dsp_state`, автоматическое восстановление сохранённого состояния EQ/Preamp/Crossfade при запуске приложения.
  - **Frontend (`src/lib/api.ts`, `src/lib/api/client.ts`, `src/lib/stores/dsp.svelte.ts`, `src/lib/components/player/AudioPanel.svelte`, `src/routes/+layout.svelte`):** синхронизация и загрузка состояния DSP при старте (`dspStore.init()`), форматирование дБ с шагом `0.5 дБ` (`formatBandDb`), кнопки `−`/`+` и безопасный ручной ввод для `Пред. усиление`, двойной клик для сброса полосы/Preamp/Crossfade.

### Изменено
- Версия проекта 4.1.0 → 4.2.0 (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`).
- В `TODO.md` закрыт пункт про эквалайзер; обновлено описание DSP и команд в `README.md`.

### Тесты
- Добавлены юнит-тесты в `src-tauri/src/dsp/mod.rs` (11 тестов: bit-exact Bypass, пустые/нечётные буферы, плоский EQ, АЧХ на 1 кГц / 32 Гц / 16 кГц, Preamp, независимость стереоканалов, нормализация/клампинг, защита от Найквиста, equal-power Crossfade), `src-tauri/src/db/mod.rs` (`settings_get_and_set_roundtrip`), `src-tauri/src/audio/player.rs` (`dsp_state_updates_lock_free_via_handle`, `crossfade_overlaps_two_tracks_and_delivers_both_track_ended`), `src-tauri/src/commands.rs` (`dsp_state_persistence_roundtrip_and_corrupt_fallback`) и `src/lib/stores/dsp.test.ts` (`hydrate`, `resetBand`, `stepPreamp`, `formatBandDb`).

## 4.1.0 — 2026-11-30

### Добавлено
- **Локальная генерация миксов в SQLite (`src-tauri/src/db/mixes.rs`, `commands.rs`, `lib.rs`):**
  - Добавлена Tauri-команда `get_mixes`, полностью заменившая фронтенд-заглушку (`slice(0, 30)`).
  - **«Микс дня»** (`daily`, обновляется раз в день): объединяет частые треки (`play_count > 0`) и близкие к ним по жанрам/исполнителям (с учётом «Избранного»), а при отсутствии истории — разнообразно перемешивает фонотеку.
  - **«Открытия недели»** (`weekly`, обновляется раз в неделю по понедельникам UTC): приоритизирует треки с `play_count = 0`, при нехватке добирает давно не воспроизводившиеся.
  - **3 микса по жанрам** (`genre`, обновляются раз в день): выбирают 3 случайных жанра из популярных в фонотеке (`25–30` треков в каждом) с фолбэком на популярных исполнителей, если в тегах меньше трёх жанров.
  - Детерминированный ГПСЧ (`SplitMix64`) по корзине дня/недели и алгоритм диверсификации `spread_tracks`, исключающий попадание подряд треков одного альбома.
- **Коллаж-обложки миксов на основе первых 4 обложек (`CoverArt.svelte`, `libraryMapper.ts`, `MediaCard.svelte`, `ReleaseModalContent.svelte`, `HeroCoverOverlay.svelte`):**
  - Функция `collectCollageCovers` собирает до 4 уникальных реальных обложек треков микса (игнорируя отсутствующие и процедурные SVG-заглушки), а `mapMixItemsToMixes` связывает ответ `get_mixes` с UI-моделью `Mix`.
  - Новый компонент `CoverArt.svelte` рендерит сетку 2×2 (4 обложки), 1+2 (3 обложки), 2 колонки (2 обложки), одиночную обложку (1 обложка) или процедурный SVG-фолбэк (0 обложек) — с полной поддержкой hero-перелёта в `HeroCoverOverlay`.

### Изменено
- Версия проекта 4.0.0 → 4.1.0 (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`).
- В `TODO.md` закрыт пункт про обложки миксов на основе первых 4 обложек.

### Тесты
- Добавлены 6 юнит-тестов в `src-tauri/src/db/mixes.rs` (пустая библиотека, расписание обновлений день/неделя, 25–30 треков и принадлежность жанрам, история прослушиваний и разнообразие альбомов, приоритет непрослушанных, фолбэк на артистов) и 2 новых теста в `src/lib/api/libraryMapper.test.ts`.

## 4.0.0 — 2026-11-30

### Добавлено
- **Заготовленный в БД плейлист «Избранное» (треки и альбомы) и персистентность плейлистов:**
  - **Схема БД (`schema.sql` 1.0.0 → 2.0.0, `db/mod.rs`):** в таблицу `playlists` добавлена колонка `system_key TEXT UNIQUE` (с мягкой миграцией `ALTER TABLE` для существующих баз и подхватом ранее созданного плейлиста «Избранное»), добавлена таблица `favorite_albums (album_id, added_at)` с каскадным удалением, при `db::init` идемпотентно создаётся системный плейлист «Избранное» (`system_key = 'favorites'`).
  - **Backend (`db/mod.rs`, `commands.rs`, `lib.rs`):** добавлены 7 Tauri-команд — `list_playlists`, `toggle_favorite_track`, `list_favorite_albums`, `toggle_favorite_album`, `create_playlist`, `add_track_to_playlist`, `remove_track_from_playlist`. Свежедобавленные в «Избранное» треки и альбомы сортируются сверху, недоступные треки (`available = 0`) отфильтровываются.
  - **Frontend (`types/index.ts`, `api.ts`, `libraryMapper.ts`, `library.svelte.ts`, `modal.svelte.ts`):** добавлены `Album.dbAlbumId`, фирменная M3-обложка «Избранного» (`makeFavoritesCover`), полная синхронизация лайков треков/альбомов и ручных плейлистов с SQLite (оптимистичное обновление с откатом при ошибке).
  - **UI (`ReleaseModalContent.svelte`, `ModalHost.svelte`, `HomeView.svelte`):** карточка «Избранное» всегда закреплена первой в секции «Плейлисты» на Главной; во всплывающем окне «Избранное» реализован M3 Segmented Button `[Треки | Альбомы]` (по макетам `09-artist-tracks.png` / `10-artist-albums.png`) со счётчиком `N альбомов / M треков`, сеткой избранных альбомов (до 3 колонок) и сохранением активной вкладки при возврате кнопкой `arrow_back`.

### Изменено
- Версия проекта 3.0.0 → 4.0.0 (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`).

### Тесты
- Добавлены юнит-тесты в `src-tauri/src/db/mod.rs` (5 тестов: сидирование, миграция v1→v2, сортировка и фильтрация треков/альбомов, CRUD плейлистов), `src/lib/stores/library.test.ts` и `src/lib/stores/modal.test.ts`.

## 3.3.0 — 2026-11-30

### Добавлено
- **Отображение аудиометаданных в полноэкранном плеере (`FullscreenPlayer.svelte`, `format.ts`, `commands.rs`, `db/mod.rs`, `indexer/mod.rs`):**
  - В `db::TrackItem` и `list_tracks` / `search_tracks` добавлены уже хранящиеся в БД поля `sampleRate`, `bitDepth`, `channels` (без изменения схемы БД).
  - Добавлена Tauri-команда `get_track_audio_info` (`lofty::probe::Probe`), возвращающая точный битрейт (`audio_bitrate` / `overall_bitrate` с расчётным фолбэком по размеру и длительности), частоту дискретизации, разрядность и число каналов; при недоступном файле используются значения из БД.
  - В `format.ts` добавлены чистые функции `formatSampleRate`, `formatChannelMode`, `formatAudioMetadata` (пример: `FLAC 16bit/44.1kHz · 950 kbps · Stereo`, `MP3 · 320 kbps · 44.1kHz · Stereo`).
  - В `FullscreenPlayer.svelte` строка аудиометаданных отображается под обложкой (с `tabular-nums`) и плавно перемещается вместе с обложкой при скрытии текста песни.
- **Сортировка альбомов (`AlbumsView.svelte`, `library.svelte.ts`):**
  - Добавлен переключатель сортировки в шапке вкладки «Альбомы»: **A–Z** (натуральная сортировка `1–…`, `A–Z`, `А–Я`), **Артист** и **Дата** (по году записи альбома `album.year`, альбомы без года всегда в конце списка) с переключением направления (`asc` / `desc`).

### Исправлено
- **Дублирование обложки при открытии модальных окон и полноэкранного плеера (`hero.svelte.ts`):**
  - `HeroTransitionStore` теперь реактивно отслеживает смонтированные целевые обложки (`mountedTargetCounts`) и скрывает исходную обложку (`isCoverHidden`) на всё время её использования — от момента клика и перелёта до закрытия модального окна и завершения обратного перелёта.

### Тесты
- Добавлены юнит-тесты в `src-tauri/src/db/mod.rs`, `src-tauri/src/commands.rs`, `src/lib/utils/format.test.ts`, `src/lib/stores/library.test.ts` и `src/lib/stores/hero.test.ts`.

## 3.2.3 — 2026-11-30

### Исправлено
- **Затемнение подложки очереди (`QueuePanel.svelte`):** scrim расширен на весь экран (`fixed inset-0`), устранена видимая горизонтальная граница обрезания затемнения поверх нижней панели в полноэкранном плеере.

## 3.2.2 — 2026-11-30

### Изменено и исправлено
- **Порядок колонок в `QueuePanel.svelte`:** блок действий (`favorite` + `more_horiz`) перенесён вправо перед кнопкой удаления `×` с фиксированной шириной (`68px`), а длительность трека сдвинута левее — между исполнителем и кнопками действий, чтобы время не «прыгало» при наведении.
- **Плавность при быстром перелистывании треков (`QueuePanel.svelte`):**
  - удалены `in:slide` / `out:slide` (вызывавшие reflow высоты на каждый кадр и «прыжки» заголовков при быстром нажатии «Следующий»);
  - список разбит на 3 стабильных контейнера («История», «Сейчас играет», «Далее»), благодаря чему заголовки секций не пересоздаются и не смещаются по вертикали;
  - `transition-all` на строках заменён на лёгкие `transition-colors`/`transition-opacity`, добавлены `contain: layout style paint` и `decoding="async"` на обложках, а с подложки окна убран `backdrop-filter: blur`, тормозивший перерисовку при смене динамической темы.

## 3.2.1 — 2026-11-30

### Изменено и исправлено
- **Окно отображения очереди (`QueuePanel.svelte`, `queueDnd.ts`):** вместо рендера всех тысяч треков очередь показывает скользящее окно — до **3 предыдущих треков** (старые плавно уходят за пределы списка с мягким затуханием верхнего элемента), **текущий трек** и до **20 следующих** (с подгрузкой по мере воспроизведения/удаления и подписью «Ещё N треков далее в очереди»).
- **Разделители секций:** добавлены компактные метки «История», «Сейчас играет» и «Далее» между соответствующими группами треков.
- **Мгновенный сброс при Drag-and-Drop:** исправлена проблема в WebView2, из-за которой после отпускания кнопки мыши требовался повторный клик — заблокирован нативный HTML5-drag/выделение текста (`select-none`, `preventDefault` на `pointerdown`/`dragstart`), добавлены `setPointerCapture`, дублирующая обработка `mouseup`/`blur` и проверка `event.buttons` в `pointermove`; расчёт линии вставки переведён на точные границы DOM-строк с учётом заголовков секций.
- **Тесты и документация:** добавлены 4 юнит-теста в `src/lib/utils/queueDnd.test.ts` (`computeQueueWindow`, `computeInsertIndexFromRects`, `computeInsertLineY`), в `TODO.md` записана задача по автоматическим рекомендациям в очереди.

## 3.2.0 — 2026-11-30

### Добавлено
- **Всплывающее окно очереди воспроизведения (M3 UI + Drag-and-Drop):**
  - `src/lib/components/player/QueuePanel.svelte`: всплывающее окно в едином стиле `ModalHost` поверх основного рабочего пространства (с сохранением доступа к `MiniPlayer`), виртуализация списка через `@tanstack/svelte-virtual`, автоматическая прокрутка при открытии с отображением до 3 предыдущих прослушанных треков (история), текущего трека (подсветка акцентом + индикатор `graphic_eq`) и следующих треков.
  - Переупорядочивание треков (включая текущий играющий без прерывания воспроизведения) через Pointer Events: полупрозрачный ghost-элемент у курсора, акцентная горизонтальная линия-индикатор вставки между строками, автоскролл у краёв списка и отмена по `Esc`.
  - `src/lib/utils/queueDnd.ts` и `src/lib/utils/queueDnd.test.ts`: чистые функции расчёта индекса вставки, целевого индекса переноса, автоскролла, стартового скролла истории и форматирования сводки очереди (10 юнит-тестов).
  - `src/lib/types/index.ts`, `src/lib/api.ts`, `src/lib/stores/player.svelte.ts`: подключены `QueueSnapshot`, команды `get_queue`, `enqueue_next`, `play_queue_index`, `remove_from_queue`, `move_queue_item`, `clear_queue` и событие `queue-changed` с проверкой `revision` и оптимистичным обновлением UI (+4 юнит-теста в `src/lib/stores/player.test.ts`).
  - Кнопка открытия очереди (`queue_music`) добавлена в `MiniPlayer.svelte` и `FullscreenPlayer.svelte`, оверлей подключён в `src/routes/+page.svelte`, закрытие по `Esc` — в `src/routes/+layout.svelte`.

## 3.1.0 — 2026-11-30

### Добавлено
- **Фоновая предзагрузка следующего трека очереди:**
  - `audio/queue.rs`: добавлен чистый метод `PlayerQueue::peek_next()` для определения следующего трека (с учётом `RepeatMode::Off | All | One` и порядка очереди) без мутации позиции, `epoch` и `revision`.
  - `audio/preloader.rs`: новый модуль с выделенным фоновым потоком `mmplayer-preload`, который заранее открывает `Decoder`, конструирует `Resampler` под частоту устройства и преддекодирует стартовый буфер PCM (`PRELOAD_TARGET_SAMPLES = CAPACITY`, 16384 сэмпла f32). Устаревшие запросы отсекаются по монотонному `generation`, битые файлы не прерывают текущий трек.
  - `audio/player.rs`: интеграция `Preloader` в `PlayerWorker` — синхронизация цели предзагрузки при старте трека и любых мутациях очереди (`enqueue`, `enqueue_next`, `remove_at`, `move_item`, `set_shuffle`, `set_repeat`), инвалидация на `stop`/`clear_queue`; при естественном EOS предзагруженный трек активируется бесшовно (без `quiesce_consumer` и `ring.clear()`), при ручном `Next` сразу заливает предбуфер в `SpscRing` до старта потребителя.
  - Покрыто юнит- и интеграционными тестами в `audio/queue.rs`, `audio/preloader.rs` и `audio/player.rs`.
- **Акцентный цвет темы из обложки альбома:**
  - Новый модуль `src/lib/theme/coverAccent.ts`: определение реальной обложки (`isRealAlbumCoverUrl`), даунскейлинг изображения на offscreen `<canvas>` до 64×64 (`computeSampleSize`), извлечение оптимального M3-цвета через `QuantizerCelebi` + `Score` из `@material/material-color-utilities` (`extractAccentFromImageBytes`) и кэширование результатов с дедупликацией параллельных запросов (`extractAccentFromCoverUrl`, `getCachedCoverAccent`).
  - `src/lib/stores/theme.svelte.ts`: добавлен `ThemeStore.setSeedFromCover(coverUrl, fallbackHex)` с защитой от гонок при быстром переключении треков (`seedRequestSeq`) и сохранением сгенерированного цвета альбома при отсутствии обложки, ошибке загрузки или монохромном изображении.
  - `src/lib/stores/player.svelte.ts` и `src/routes/+layout.svelte`: переключение темы при активации трека и обновлении `playerStore.currentTrack` переведено на `themeStore.setSeedFromCover`. Плейлисты не изменялись.
  - Покрыто юнит-тестами в `src/lib/theme/coverAccent.test.ts` (11 тестов) и `src/lib/stores/theme.test.ts` (6 тестов).

## 3.0.0 — 2026-11-30

### Исправлено
- **Альбомы больше не дробятся по исполнителям треков.** Группировка альбомов учитывает тег Album Artist (`TPE2` / `ALBUMARTIST`); без тега — фолбэк: первый исполнитель трека по (папка, название альбома) в отсортированном порядке. Старые БД мигрируют при пересканировании: дроблёные альбомы перепарсиваются и перегруппировываются, осиротевшие строки альбомов и исполнителей удаляются.
- **Дробление по разным строкам Album Artist устранено мажоритарно.** Если треки одного альбома несут разные TPE2 (например, `AJR` и `AJR, Blue Man Group`), исполнитель альбома выбирается большинством голосов TPE2 среди треков группы (папка + название альбома); при равенстве — лексикографически меньший. Карточка альбома остаётся одной.
- **Мёртвые строки больше не удерживают карточки альбомов.** Очистка при скане удаляет альбомы, у которых не осталось доступных треков (недоступные строки с `available = 0` не препятствуют удалению). Недоступные треки при этом сохраняются — отложенное удаление.
- **Sweep недоступных треков при старте приложения** (`db::mark_missing_tracks`): файлы, исчезнувшие между сессиями, помечаются `available = 0` ещё до первого скана папок — мёртвые строки сразу исчезают из библиотеки и разблокируют удаление своих альбомов.
- **Обложки:** при ошибке загрузки изображения (битый файл, недоступный asset-путь) `<img>` автоматически заменяется процедурной SVG-заглушкой — Svelte-действие `coverFallback` (`$lib/utils/coverFallback`) подключено ко всем местам отображения обложек (Главная, Альбомы, Треки, плеер, модалки, Hero-анимация, мини-плеер).

### Изменено
- `TrackItem` дополнен полями `albumId` (стабильная идентичность альбома из БД) и `albumArtistName` (исполнитель альбома); фронтенд группирует альбомы по `albumId`, карточка альбома показывает исполнителя альбома, статистика исполнителей остаётся по трекам.
- Версия проекта 2.3.0 → 3.0.0 (package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock, src-tauri/tauri.conf.json).

## 2.4.1 — 2026-11-30

### Исправлено
- Исправлен критический баг, из-за которого при нажатии кнопки перемешки («Вперемешку» в сайдбаре, а также перемешивание альбома/артиста) первым треком всегда запускался один и тот же трек с индексом `0`:
  - В бэкенд (`commands.rs`, `lib.rs`) добавлена команда `play_tracks_shuffled(trackIds)`, запускающая `PlayerHandle::play_shuffled` (перемешивание всех треков включая стартовый).
  - В `src/lib/api.ts` и `src/lib/stores/player.svelte.ts` кнопка `playLibraryShuffled()` переведена на `play_library_shuffled`, а `playTracks(..., { shuffle: true })` — на `play_tracks_shuffled` вместо связки `set_shuffle(true) + play_tracks(ids, 0)`.
  - Добавлены тесты на вариативность первого трека при повторном перемешивании (`audio/queue.rs`, `src/lib/stores/player.test.ts`).

## 2.4.0 — 2026-11-30

### Добавлено
- Полноценный бэкенд очереди воспроизведения и основа для перемешки всей фонотеки (без изменений UI и схемы БД):
  - `audio/queue.rs`: добавлены `QueueSnapshot` (`trackIds`, `currentIndex`, `shuffle`, `repeat`, `revision`), `RemoveOutcome`, энтропийный PRNG (с `PlayerQueue::with_seed` для детерминированных тестов), `set_queue_shuffled` (перемешивание всех треков включая стартовый), `enqueue_next`, `jump_to_index`, `remove_at`, `move_item`, `clear`, `len`, `is_empty`, `position`, `ordered_track_ids`, `snapshot`, `revision`.
  - `audio/player.rs`: удалено дублирующее зеркало `QueueMirror`, `PlayerWorker` и `PlayerHandle` синхронизируют `QueueSnapshot` напрямую из `PlayerQueue`; добавлены команды и методы `play_shuffled`, `enqueue_next`, `play_at`, `remove_at`, `move_item`, `clear_queue`, `queue_snapshot`.
  - `db/mod.rs`: добавлена выборка `list_playable_tracks` (`available = 1`, без лимита `TRACKS_LIMIT`) для перемешки всей фонотеки.
  - `commands.rs` / `lib.rs`: зарегистрированы 7 новых Tauri-команд (`get_queue`, `play_library_shuffled`, `enqueue_next`, `play_queue_index`, `remove_from_queue`, `move_queue_item`, `clear_queue`) и событие `queue-changed` в `emitter_loop`.
  - Покрыто юнит- и интеграционными тестами в `audio/queue.rs`, `audio/player.rs`, `db/mod.rs` и `commands.rs`.

## 2.3.0 — 2026-11-30

### Добавлено
- Чтение тегов, обложек и текстов песен для отображения в плеере.
- Бэкенд: извлечение встроенных обложек через `lofty` с дисковым кэшем в `app_data_dir/covers`; fallback на файлы `cover.jpg` / `folder.jpg` / `front.jpg` / `albumart.jpg` (копируются в кэш, итоговый путь всегда внутри кэша); инвалидация кэша по хэшу источника (путь + `mtime`); backfill обложек для альбомов без `cover_path` при повторном скане без изменения файлов.
- Модуль `lyrics`: парсер `.lrc` (несколько меток на строку, сортировка, тег `[offset]` нормализуется в таймкоды строк), встроенные `SYLT` (мс) и `USLT` через `lofty`, обычный текст как fallback; write-through кэш в таблицу `lyrics`.
- Новая команда `get_track_lyrics`: при недоступном файле-источнике отдаёт текст из кэша БД.
- `TrackItem.cover_path` через `LEFT JOIN albums` в `list_tracks` и `search_tracks`.
- Фронтенд: реальные обложки через asset-протокол (`assetProtocol enable` + scope `$APPDATA/**/*`, Cargo-фича `protocol-asset`, резолвер `convertFileSrc`) с процедурной SVG-заглушкой как fallback; для альбома побеждает первая найденная обложка; `TrackLyrics.offsetMs` — информационное поле.

### Изменено
- Версия проекта 2.0.0 → 2.3.0 (package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/tauri.conf.json).

## 2.2.5 — 2026-11-30

### Исправлено
- Выровнена колонка «Длительность» и шапка таблицы в `TracksView.svelte`: заголовок и значения длительности центрированы (`justify-center text-center`), а правый отступ шапки (`pr-[31px]`) компенсирует ширину полосы прокрутки (`7px`) тела таблицы, устраняя горизонтальный сдвиг колонок.

## 2.2.4 — 2026-11-30

### Изменено
- Переработана таблица раздела «Треки» (`TracksView.svelte`) в соответствии с новым макетом `03-tracks-new.png`:
  - колонка «Время» переименована в «Длительность», сделана сортируемой (`durationMs`) и перенесена перед блоком кнопок действий;
  - справа от длительности выведены три кнопки действий: `favorite` (избранное), `add` (добавить в плейлист) и `more_horiz` (`...`, контекстное меню трека с воспроизведением, добавлением в очередь, переходом к исполнителю/альбому, добавлением в плейлист и избранным);
  - добавлен метод `playerStore.enqueueTrack` (подключён к IPC-команде `enqueue` и fallback-очереди) и юнит-тесты (`player.test.ts`, сортировка по `durationMs` в `library.test.ts`).

## 2.2.3 — 2026-11-30

### Исправлено
- Исправлено отображение номера трека и кнопки Play в списках треков (`app.css`, `ReleaseModalContent`, `ArtistModalContent`, `TracksView`):
  - базовые правила `.material-symbol` и `.icon-play-morph` перенесены в `@layer components`, чтобы утилиты Tailwind CSS v4 (`hidden`, `group-hover:inline-flex`) корректно скрывали иконку `play_arrow` до наведения и не накладывали её на номер трека;
  - увеличены ширина колонки номера и отступ до названия трека (`w-8`, `gap-4` в модалках релиза/артиста; `48px` в таблице треков).
- Исправлена критическая ошибка во вкладке «Треки» (`TracksView`), из-за которой список треков мог оставаться пустым или падать при фильтрации:
  - `createVirtualizer` вынесен из `$derived` в единый экземпляр с синхронизацией `scrollEl` и `tracks.length` через `$effect` + `untrack(() => $virtualizer.setOptions(...))`, чтобы виртуализатор гарантированно измерял контейнер после монтирования и при переключении вида «Карточки / Список»;
  - добавлен модуль `src/lib/utils/virtualTracks.ts` (и 3 юнит-теста в `virtualTracks.test.ts`) для безопасной фильтрации устаревших индексов виртуализатора при сужении списка и сброса `scrollTop` при выходе за пределы новой высоты.

## 2.2.2 — 2026-11-29

### Исправлено
- Исправлена отрисовка обложек при Hero-анимации открытия и закрытия карточек (`ModalHost`, `HeroCoverOverlay`, `hero.svelte.ts`):
  - устранён конфликт между `dialogIn` (`m3Modal` scale/shift) и `registerTarget`, из-за которого целевая обложка могла смещаться и прыгать в конце перелёта;
  - добавлено вычисление видимых границ скролл-контейнера (`computeClipInsets` + `clip-path: inset(...)`), чтобы частично скрытые карточки у краёв списка (например, у `MiniPlayer`) не вылезали поверх мини-плеера при разворачивании/сворачивании;
  - начальный `transform` и `clip-path` задаются inline на кадре 0, а целевая обложка скрывается через `isTargetHidden` до старта полёта — устранены мерцание и двойная отрисовка обложки.

## 2.2.1 — 2026-11-29

### Исправлено
- Исправлен визуальный баг в `FullscreenPlayer` при скрытии текста песни (кнопка «Тт»): ранее переключение CSS Grid с `1fr 1fr` на `1fr` во время `out:fade` выталкивало блок текста под обложку. Теперь колонка текста позиционируется абсолютно в правой половине, а обложка плавно смещается между центром и левой половиной экрана.

## 2.2.0 — 2026-11-29

### Добавлено
- **Анимации всплывающих окон и оверлеев (M3 Motion):** добавлен модуль `src/lib/utils/motion.ts` с переходами `m3Modal`, `m3Popover`, `m3Toast` и кривой `m3EmphasizedEase` (с поддержкой `prefers-reduced-motion`). Плавное появление и скрытие подключены для `ModalHost` (включая смену содержимого по стеку), `FullscreenPlayer`, `AudioPanel`, `AddToPlaylistMenu` и всплывающих ошибок в `+page.svelte`.
- **Shared-element (Hero/FLIP) анимация обложек:** добавлены `src/lib/stores/hero.svelte.ts` и `src/lib/components/ui/HeroCoverOverlay.svelte`. При открытии альбома, микса, плейлиста, карточки артиста (в сетке и списке) или разворачивании `MiniPlayer` в `FullscreenPlayer` обложка плавно увеличивается и перелетает из исходной позиции в целевую с компенсацией скругления углов, а при закрытии (кнопкой, по фону или `Esc`) — сворачивается обратно.
- **Плавные анимации всех иконок и морфинг Play/Pause:** в `Icon.svelte` реализован плавный SVG-морфинг между `play_arrow` и `pause` через `Tween.of` (`svelte/motion`), а для всех остальных иконок (`app.css`) добавлены плавные переходы `FILL`, микро-анимации при наведении/нажатии, семантические движения (`settings`, `close`, `skip_next`, `skip_previous`, `arrow_back`, `keyboard_arrow_down`), пульсация `graphic_eq`, `icon-pop` при активации (например, `favorite`) и `icon-swap` при смене иконки.
- **Тесты:** добавлены юнит-тесты `src/lib/utils/motion.test.ts` (6 тестов) и `src/lib/stores/hero.test.ts` (2 теста).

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

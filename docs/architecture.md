# Архитектура проекта MMPlayer

```text
mmplayer/
├── src-tauri/                  # Rust Backend
│   ├── src/
│   │   ├── audio/              # Плеер, декодер (Symphonia), буфер, вывод (CPAL)
│   │   ├── dsp/                # Эквалайзер (Biquad-фильтры), эффекты, режим Bypass
│   │   ├── indexer/            # Сканер файлов (Rayon + Lofty) и watcher (Notify)
│   │   ├── lyrics/             # Парсер .lrc и встроенных тегов текстов
│   │   ├── db/                 # SQLite схема, миграции, запросы, генератор миксов (mixes.rs)
│   │   └── commands/           # Tauri IPC команды для фронтенда
│   └── Cargo.toml
├── src/                        # Frontend (TypeScript + Svelte 5)
│   ├── app.css                 # M3-токены, Tailwind CSS и Material Symbols Rounded
│   ├── lib/
│   │   ├── styles/             # m3-shape.css — единый источник токенов радиусов (shape) и отступов (4dp spacing) с правилами концентрических радиусов
│   │   ├── api.ts              # Типизированные Tauri IPC-команды и подписки на события (28 команд + 6 событий)
│   │   ├── api/                # Адаптер настроек/диалога, маппер SQLite→UI (libraryMapper) и fallback mockData
│   │   ├── components/
│   │   │   ├── layout/         # Header, Sidebar (свёрнутый/развёрнутый), MiniPlayer
│   │   │   ├── modals/         # Единый ModalHost (Релиз / Избранное с вкладками Треки·Альбомы, Артист, Свойства трека, Настройки) со стеком
│   │   │   ├── player/         # FullscreenPlayer и AudioPanel (Crossfade + 10-band EQ)
│   │   │   ├── ui/             # Icon (морфинг play/pause), CoverArt (коллаж 2×2), MediaCard, HeroCoverOverlay, ViewModeMenu, AddToPlaylistMenu, TrackContextMenu
│   │   │   └── views/          # HomeView, TracksView (виртуализация + переход к текущему треку), AlbumsView, ArtistsView
│   │   ├── stores/             # Реактивные сторы (Svelte 5 runes) и их тесты: library, player, theme, modal, dsp, hero, playlistMenu (+ playlistMenu.test.ts), playlistEdit (+ playlistEdit.test.ts), trackMenu
│   │   ├── theme/              # Генератор M3 HCT-палитры (@material/material-color-utilities, включая OLED), извлечение акцента из обложек (coverAccent) и хелперы настроек тем (themeSettings)
│   │   ├── types/              # Строгие TypeScript-модели фонотеки, плеера и DSP
│   │   └── utils/              # Форматирование длительности, склонения, синхронизация текста, M3-анимации (motion), переходы обложек (trackTransition + trackTransition.test.ts), автоскрытие скроллбаров (autoScrollbars), хелперы виртуализации (virtualTracks)
│   └── routes/                 # Корневой layout и главная страница SPA
├── static/
│   └── fonts/                  # Локальный шрифт material-symbols-rounded.woff2
├── docs/                       # Документация к проекту
├── mockups/                    # Макеты интерфейса
├── AGENTS.md
├── TODO.md
└── README.md
```

//! MMPlayer — точка входа бэкенда: инициализация БД, плеера и регистрация команд.

pub mod audio;
mod commands;
mod db;
pub mod dsp;
mod indexer;
mod lyrics;
mod playlist_io;

mod state;

use audio::player::PlayerHandle;
use commands::PlaybackEventLoop;
use state::AppState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, RunEvent};

/// Стоп-флаг + хэндл spectrum-потока (dsp/spectrum.rs): эмиттер события
/// `spectrum` для канваса параметрического EQ. Гасится в RunEvent::Exit
/// вместе с emitter-потоком.
struct SpectrumLoopHandle {
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // БД живёт в профиле приложения: %APPDATA%/com.pepesugar.mmplayer.
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("не удалось получить каталог данных приложения");
            std::fs::create_dir_all(&data_dir)
                .expect("не удалось создать каталог данных приложения");
            let db_path = data_dir.join("mmplayer.db");
            let conn = db::open_at(&db_path).expect("не удалось открыть/инициализировать БД");
            // Sweep недоступных треков при старте: файлы, исчезнувшие между
            // сессиями, помечаются available = 0 ещё до первого скана папок —
            // иначе мёртвые строки блокировали бы карточки альбомов до скана.
            let marked = db::mark_missing_tracks(&conn).unwrap_or_else(|e| {
                eprintln!("mark_missing_tracks: {e}");
                0
            });
            if marked > 0 {
                eprintln!("mark_missing_tracks: помечено недоступных треков: {marked}");
            }
            let saved_dsp_state = commands::load_persisted_dsp_state(&conn);
            let saved_vst_chain = commands::load_persisted_vst_chain(&conn);
            app.manage(AppState::new(conn));

            // Плеер — ОТДЕЛЬНЫЙ managed state (не внутри AppState: не смешивать
            // Mutex<Connection> с аудио-состоянием; порядок локов: БД → плеер).
            let player = PlayerHandle::spawn();
            player.set_dsp_state(saved_dsp_state);
            {
                let mut engine = player.vst_engine();
                if let Err(err) = engine.sync_chain(&saved_vst_chain) {
                    eprintln!("vst_chain: часть плагинов не загрузилась: {err}");
                }
            }
            app.manage(player.clone());

            // Emitter-поток — единственный потребитель take_event (обязательство
            // ревью 3.3/3.4): события плеера → Tauri-события; поток-писатель со
            // своим соединением БД пишет play_events (EventWriter).
            let event_loop =
                commands::spawn_playback_event_loop(app.handle().clone(), player.clone(), db_path)?;
            app.manage(event_loop);

            // Спектроанализатор (канвас параметрического EQ): отдельный поток
            // эмитит событие `spectrum`, гасится вместе с emitter при выходе.
            let (spectrum_stop, spectrum_thread) =
                commands::spawn_spectrum_loop(app.handle().clone(), &player)?;
            app.manage(SpectrumLoopHandle {
                stop: spectrum_stop,
                thread: Mutex::new(Some(spectrum_thread)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Библиотека (существующие).
            commands::greet,
            commands::list_folders,
            commands::add_folder,
            commands::remove_folder,
            commands::reset_library,
            commands::scan_folder,
            commands::list_tracks,
            commands::search_tracks,
            commands::get_artist_split_exceptions,
            commands::set_artist_split_exceptions,
            commands::library_stats,
            commands::get_track_lyrics,
            commands::get_track_audio_info,
            commands::get_track_properties,

            // Плейлисты, миксы и «Избранное».
            commands::list_playlists,
            commands::get_mixes,
            commands::toggle_favorite_track,
            commands::list_favorite_albums,
            commands::toggle_favorite_album,
            commands::create_playlist,
            commands::add_track_to_playlist,
            commands::remove_track_from_playlist,
            commands::delete_playlist,
            commands::rename_playlist,
            commands::update_playlist,
            commands::read_cover_image_preview,
            commands::set_playlist_cover,
            commands::clear_playlist_cover,
            commands::export_playlist,
            commands::import_playlist,

            // Плеер (задача 3.4).
            commands::play_tracks,
            commands::play_track,
            commands::enqueue,
            commands::pause,
            commands::resume,
            commands::stop,
            commands::next_track,
            commands::previous_track,
            commands::seek,
            commands::set_volume,
            commands::set_shuffle,
            commands::set_repeat,
            commands::player_state,

            // Очередь воспроизведения и перемешка библиотеки.
            commands::get_queue,
            commands::play_tracks_shuffled,
            commands::play_library_shuffled,
            commands::enqueue_next,
            commands::play_queue_index,
            commands::remove_from_queue,
            commands::move_queue_item,
            commands::clear_queue,

            // DSP и 10-полосный эквалайзер.
            commands::get_dsp_state,
            commands::set_dsp_state,
            commands::set_spectrum_enabled,
            commands::list_vst_plugins,
            commands::add_vst_plugin,
            commands::remove_vst_plugin,
            commands::set_vst_plugin_enabled,
            commands::reorder_vst_plugins,
            commands::set_vst_plugin_params,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // Спека фазы 3: в exit-пути допускается блокировка до 2 с
                // (panic = "abort" — на Drop деструкторы не рассчитывать).
                // Сначала плеер (прекращает события), затем flush EventWriter.
                app.state::<PlayerHandle>().shutdown();
                app.state::<PlaybackEventLoop>().flush();
                // Спектроанализатор: флаг + ограниченный join.
                let spectrum = app.state::<SpectrumLoopHandle>();
                spectrum.stop.store(true, Ordering::Release);
                if let Some(handle) = spectrum.thread.lock().ok().and_then(|mut s| s.take()) {
                    let _ = handle.join();
                }
            }
        });
}



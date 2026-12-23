//! Фоновая предзагрузка следующего трека очереди.
//!
//! Модуль открывает файл следующего трека (`Decoder`), конструирует ресемплер
//! (`Resampler`) под текущую частоту устройства и заранее декодирует стартовый
//! PCM-буфер ([`PRELOAD_TARGET_SAMPLES`]) в выделенном фоновом потоке
//! `mmplayer-preload`.
//!
//! За счёт этого:
//! * дисковый I/O, probe symphonia и инициализация FFT-ресемплера не блокируют
//!   decode-поток и команды управления (`Pause`/`Seek`/`Volume`);
//! * при автопереходе по EOS и при ручном `Next` первый буфер уже готов и
//!   мгновенно заполняет `SpscRing` без underrun;
//! * ошибки предзагрузки не прерывают текущий трек: битый файл не кэшируется,
//!   а при реальном переходе отрабатывает штатный путь `TrackError` + авто-skip.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use super::decoder::{DecodeStep, Decoder};
use super::queue::QueueItem;
use super::resampler::Resampler;
use super::ring::CAPACITY;

/// Целевой объём преддекодированного PCM (f32 сэмплов): полная ёмкость `SpscRing`
/// (16384 сэмпла = 8192 стерео-кадра ≈ 170 мс при 48 кГц).
pub const PRELOAD_TARGET_SAMPLES: usize = CAPACITY;

/// Число каналов на входе ресемплера (декодер всегда выдаёт стерео).
const RESAMPLER_CHANNELS: usize = 2;

/// Полностью подготовленный к мгновенному запуску следующий трек.
pub struct PreloadedTrack {
    /// Метаданные элемента очереди.
    pub item: QueueItem,
    /// Частота устройства, под которую создан ресемплер и предбуфер.
    pub device_rate: u32,
    /// Открытый декодер, остановленный сразу после преддекодированных пакетов.
    pub decoder: Decoder,
    /// Готовый ресемплер (или `None` при совпадении частот).
    pub resampler: Option<Resampler>,
    /// Недособранный входной хвост ресемплера (меньше `input_frames_next()`).
    pub pending_input: Vec<f32>,
    /// Преддекодированные и ресемплированные сэмплы для мгновенной записи в ring.
    pub initial_output: Vec<f32>,
    /// `true`, если короткий трек целиком декодирован в `initial_output` (включая flush).
    pub eof_reached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreloadTarget {
    track_id: i64,
    path: PathBuf,
    device_rate: u32,
}

impl PreloadTarget {
    fn from_item(item: &QueueItem, device_rate: u32) -> Self {
        Self {
            track_id: item.track_id,
            path: item.path.clone(),
            device_rate,
        }
    }
}

enum PreloadRequest {
    Load {
        generation: u64,
        item: QueueItem,
        device_rate: u32,
    },
    Shutdown,
}

struct PreloadResponse {
    generation: u64,
    result: Result<PreloadedTrack, String>,
}

/// Управляющий кэш фоновой предзагрузки. Живёт внутри `PlayerWorker`
/// (один владелец, без блокировок на горячем пути).
pub struct Preloader {
    tx: Sender<PreloadRequest>,
    rx: Receiver<PreloadResponse>,
    worker: Option<JoinHandle<()>>,
    generation: u64,
    target: Option<PreloadTarget>,
    ready: Option<PreloadedTrack>,
}

impl Preloader {
    /// Запускает фоновый поток `mmplayer-preload`.
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<PreloadRequest>();
        let (resp_tx, resp_rx) = mpsc::channel::<PreloadResponse>();

        let worker = thread::Builder::new()
            .name("mmplayer-preload".to_owned())
            .spawn(move || preload_worker_loop(req_rx, resp_tx))
            .ok();

        Self {
            tx: req_tx,
            rx: resp_rx,
            worker,
            generation: 0,
            target: None,
            ready: None,
        }
    }

    /// Синхронизирует цель предзагрузки с текущим следующим треком очереди.
    ///
    /// Идемпотентен: если запрашивается тот же `(track_id, path, device_rate)`,
    /// повторная загрузка не запускается и готовый кэш не сбрасывается.
    pub fn request(&mut self, item: Option<&QueueItem>, device_rate: u32) {
        self.poll();

        let Some(item) = item else {
            self.invalidate();
            return;
        };
        if device_rate == 0 {
            self.invalidate();
            return;
        }

        let desired = PreloadTarget::from_item(item, device_rate);
        if self.target.as_ref() == Some(&desired) {
            return;
        }

        self.generation = self.generation.wrapping_add(1);
        self.target = Some(desired);
        self.ready = None;

        if self.worker.is_some() {
            let _ = self.tx.send(PreloadRequest::Load {
                generation: self.generation,
                item: item.clone(),
                device_rate,
            });
        }
    }

    /// Неблокирующе забирает готовые ответы фонового потока.
    /// Устаревшие ответы (с прошлым `generation`) отбрасываются.
    pub fn poll(&mut self) {
        while let Ok(response) = self.rx.try_recv() {
            if response.generation != self.generation {
                continue;
            }
            match response.result {
                Ok(track) => self.ready = Some(track),
                Err(_) => self.ready = None,
            }
        }
    }

    /// Возвращает предзагруженный трек, если он готов и совпадает с ожидаемым
    /// `(track_id, path, device_rate)`.
    pub fn take_ready(&mut self, item: &QueueItem, device_rate: u32) -> Option<PreloadedTrack> {
        self.poll();
        let matches = self.ready.as_ref().is_some_and(|preloaded| {
            preloaded.item.track_id == item.track_id
                && preloaded.item.path == item.path
                && preloaded.device_rate == device_rate
        });
        if !matches {
            return None;
        }
        self.target = None;
        self.ready.take()
    }

    /// Инвалидирует текущий кэш и все незавершённые фоновые запросы.
    pub fn invalidate(&mut self) {
        if self.target.is_some() || self.ready.is_some() {
            self.generation = self.generation.wrapping_add(1);
            self.target = None;
            self.ready = None;
        }
    }

    /// Graceful-остановка фонового потока предзагрузки.
    pub fn shutdown(&mut self) {
        self.invalidate();
        let _ = self.tx.send(PreloadRequest::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    /// Проверка готовности предзагрузки для конкретного `track_id` (для тестов).
    #[cfg(test)]
    pub(crate) fn is_ready_for(&mut self, track_id: i64) -> bool {
        self.poll();
        self.ready
            .as_ref()
            .is_some_and(|track| track.item.track_id == track_id)
    }

    /// Идентификатор готового предзагруженного трека (для тестов).
    #[cfg(test)]
    pub(crate) fn ready_track_id(&self) -> Option<i64> {
        self.ready.as_ref().map(|track| track.item.track_id)
    }
}

/// Цикл фонового потока: перед каждой задачей дрейнит устаревшие запросы,
/// чтобы при быстром перелистывании очереди декодировать только актуальный трек.
fn preload_worker_loop(req_rx: Receiver<PreloadRequest>, resp_tx: Sender<PreloadResponse>) {
    while let Ok(first) = req_rx.recv() {
        let mut latest = match first {
            PreloadRequest::Load {
                generation,
                item,
                device_rate,
            } => (generation, item, device_rate),
            PreloadRequest::Shutdown => break,
        };

        let mut should_shutdown = false;
        while let Ok(next) = req_rx.try_recv() {
            match next {
                PreloadRequest::Load {
                    generation,
                    item,
                    device_rate,
                } => latest = (generation, item, device_rate),
                PreloadRequest::Shutdown => {
                    should_shutdown = true;
                    break;
                }
            }
        }
        if should_shutdown {
            break;
        }

        let (generation, item, device_rate) = latest;
        let result = preload_track(item, device_rate);
        if resp_tx.send(PreloadResponse { generation, result }).is_err() {
            break;
        }
    }
}

/// Синхронно открывает файл, создаёт ресемплер и преддекодирует стартовый буфер.
pub fn preload_track(item: QueueItem, device_rate: u32) -> Result<PreloadedTrack, String> {
    let mut decoder = Decoder::open(&item.path).map_err(|err| err.to_string())?;
    let mut resampler = Resampler::new(decoder.sample_rate(), device_rate, RESAMPLER_CHANNELS)
        .ok()
        .flatten();

    let mut pending_input: Vec<f32> = Vec::new();
    let mut initial_output: Vec<f32> = Vec::with_capacity(PRELOAD_TARGET_SAMPLES);
    let mut chunk_scratch: Vec<f32> = Vec::new();
    let mut eof_reached = false;

    while initial_output.len() < PRELOAD_TARGET_SAMPLES {
        match decoder.next_chunk(&mut chunk_scratch) {
            Ok(DecodeStep::Chunk) => {
                if let Some(res) = resampler.as_mut() {
                    pending_input.extend_from_slice(&chunk_scratch);
                    loop {
                        let need_frames = res.input_frames_next();
                        let have_frames = pending_input.len() / RESAMPLER_CHANNELS;
                        if have_frames < need_frames {
                            break;
                        }
                        let group_len = need_frames * RESAMPLER_CHANNELS;
                        let out = res
                            .process(&pending_input[..group_len])
                            .map_err(|err| err.to_string())?;
                        initial_output.extend_from_slice(&out);
                        pending_input.drain(..group_len);
                    }
                } else {
                    initial_output.extend_from_slice(&chunk_scratch);
                }
            }
            Ok(DecodeStep::End) => {
                if let Some(res) = resampler.as_mut() {
                    let avail_frames = pending_input.len() / RESAMPLER_CHANNELS;
                    if avail_frames > 0 {
                        let out = res
                            .process_partial(&pending_input, avail_frames)
                            .map_err(|err| err.to_string())?;
                        initial_output.extend_from_slice(&out);
                    }
                    pending_input.clear();
                    let tail = res.flush().map_err(|err| err.to_string())?;
                    initial_output.extend_from_slice(&tail);
                }
                eof_reached = true;
                break;
            }
            Err(err) => return Err(err.to_string()),
        }
    }

    Ok(PreloadedTrack {
        item,
        device_rate,
        decoder,
        resampler,
        pending_input,
        initial_output,
        eof_reached,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const WAIT_TIMEOUT: Duration = Duration::from_secs(5);
    const WAIT_STEP: Duration = Duration::from_millis(5);

    fn write_wav_fixture(file_name: &str, sample_rate: u32, frames: usize) -> PathBuf {
        let path = std::env::temp_dir().join(file_name);
        let data_len = (frames * 2 * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);

        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());

        for frame in 0..frames {
            let t = frame as f32 / sample_rate as f32;
            let left = (t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 0.5;
            let right = -left;
            bytes.extend_from_slice(&((left * 32767.0) as i16).to_le_bytes());
            bytes.extend_from_slice(&((right * 32767.0) as i16).to_le_bytes());
        }

        std::fs::write(&path, bytes).expect("фикстура должна записываться");
        path
    }

    fn queue_item(track_id: i64, path: PathBuf, duration_ms: i64) -> QueueItem {
        QueueItem {
            track_id,
            path,
            duration_ms,
            rg_track_gain_db: None,
            rg_album_gain_db: None,
        }
    }

    fn wait_ready(preloader: &mut Preloader, track_id: i64) {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while !preloader.is_ready_for(track_id) {
            assert!(
                Instant::now() < deadline,
                "предзагрузка трека {track_id} не завершилась за таймаут"
            );
            thread::sleep(WAIT_STEP);
        }
    }

    #[test]
    fn preload_track_fills_initial_buffer_bypass_and_resampled() {
        let path_48k = write_wav_fixture("mmplayer_preload_48k.wav", 48_000, 48_000);
        let preloaded = preload_track(queue_item(1, path_48k, 1000), 48_000)
            .expect("48k WAV должен предзагружаться");
        assert!(preloaded.resampler.is_none(), "при 48k→48k ресемплер не нужен");
        assert!(
            preloaded.initial_output.len() >= PRELOAD_TARGET_SAMPLES,
            "предбуфер должен содержать не менее PRELOAD_TARGET_SAMPLES сэмплов"
        );
        assert!(!preloaded.eof_reached, "секундный трек не должен закончиться за 170 мс");

        let path_44k = write_wav_fixture("mmplayer_preload_44k.wav", 44_100, 44_100);
        let resampled = preload_track(queue_item(2, path_44k, 1000), 48_000)
            .expect("44.1k WAV должен предзагружаться с ресемплером");
        assert!(resampled.resampler.is_some(), "при 44.1k→48k должен создаваться ресемплер");
        assert!(resampled.initial_output.len() >= PRELOAD_TARGET_SAMPLES);
        assert!(!resampled.eof_reached);
    }

    #[test]
    fn preload_short_track_marks_eof_reached() {
        // 1000 кадров = 2000 сэмплов < PRELOAD_TARGET_SAMPLES (16384).
        let short_path = write_wav_fixture("mmplayer_preload_short.wav", 48_000, 1000);
        let preloaded = preload_track(queue_item(3, short_path, 20), 48_000)
            .expect("короткий трек должен предзагружаться");
        assert!(preloaded.eof_reached, "короткий трек должен целиком уместиться в предбуфер");
        assert_eq!(preloaded.initial_output.len(), 2000);
    }

    #[test]
    fn preloader_async_hit_miss_idempotency_and_invalidation() {
        let path_a = write_wav_fixture("mmplayer_preloader_a.wav", 48_000, 48_000);
        let path_b = write_wav_fixture("mmplayer_preloader_b.wav", 48_000, 48_000);
        let item_a = queue_item(10, path_a, 1000);
        let item_b = queue_item(20, path_b, 1000);

        let mut preloader = Preloader::spawn();
        preloader.request(Some(&item_a), 48_000);
        wait_ready(&mut preloader, 10);

        // Повторный request того же трека не сбрасывает готовый кэш.
        preloader.request(Some(&item_a), 48_000);
        assert!(preloader.is_ready_for(10));

        // Запрос с другим track_id или device_rate — промах без потери кэша.
        assert!(preloader.take_ready(&item_b, 48_000).is_none());
        assert!(preloader.take_ready(&item_a, 44_100).is_none());

        // Забираем готовый трек A.
        let taken = preloader
            .take_ready(&item_a, 48_000)
            .expect("готовый трек A должен отдаваться");
        assert_eq!(taken.item.track_id, 10);
        assert!(taken.initial_output.len() >= PRELOAD_TARGET_SAMPLES);
        assert!(preloader.take_ready(&item_a, 48_000).is_none(), "повторный take_ready — None");

        // Смена цели с A на B инвалидирует A и предзагружает B.
        preloader.request(Some(&item_a), 48_000);
        preloader.request(Some(&item_b), 48_000);
        wait_ready(&mut preloader, 20);
        assert!(preloader.take_ready(&item_a, 48_000).is_none());
        let taken_b = preloader.take_ready(&item_b, 48_000).expect("трек B должен быть готов");
        assert_eq!(taken_b.item.track_id, 20);

        // Инвалидация при ошибке отсутствующего файла не паникует.
        let missing = queue_item(99, PathBuf::from("mmplayer_preload_missing.wav"), 1000);
        preloader.request(Some(&missing), 48_000);
        thread::sleep(Duration::from_millis(50));
        preloader.poll();
        assert!(preloader.take_ready(&missing, 48_000).is_none());

        preloader.shutdown();
    }
}

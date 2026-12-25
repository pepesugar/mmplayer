//! Ядро плеера: командный канал, snapshot, decode-поток и cpal-вывод.
//!
//! ## Архитектура
//! * [`PlayerHandle`] — публичный API для Tauri-команд (задача 3.4): команды
//!   через `SyncSender` (bounded 16), снимок состояния под `Arc<RwLock>`,
//!   атомики (volume/epoch/eos/seek_base_ms/played_frames) и приём событий
//!   (`TrackEnded`/`TrackError`) через внутренний mpsc с watermark-инвалидацией
//!   (`stale_below_epoch`, см. [`PlayerHandle::take_event`]).
//! * Decode-поток — единственный владелец декодера, ресемплера и очереди:
//!   `recv_timeout`-цикл команд, декодирование в ring buffer, seek, EOS-переход
//!   через [`PlayerQueue::advance_on_eos`], авто-skip при ошибке файла.
//! * cpal-поток открывается ЛЕНИВО при первой `Play` (WASAPI-инициализация
//!   может блокировать — недопустимо в `setup()`). Один `Stream` на время
//!   жизни приложения; pause/resume через `StreamTrait`; error_callback
//!   только сигнализирует в канал — пересоздание потока вне колбэка.
//! * Колбэк данных — ТОЛЬКО: `ring.pop_slice` → `DspPipeline::process_in_place`
//!   → gain ramp → `played_frames`. Никаких аллокаций, блокирующих локов,
//!   диска, SQL, логов и emit.
//!
//! ## Позиция
//! Чистая функция [`position_ms`] от целых счётчиков:
//! `seek_base_ms + (played_frames − output_delay) · 1000 / device_rate`,
//! с обрезкой по длительности трека ([`clamp_to_duration`]) — flush-тишина
//! ресемплера и недокрученный underrun не уводят позицию за конец трека.
//!
//! ## Синхронизация `ring.clear()`
//! `SpscRing::clear()` требует остановленных участников (обязательство
//! ревью 3.1). Перед любой очисткой ring decode-поток: отключает колбэк
//! (`callback_enabled = false`), ставит cpal-поток на паузу и выдерживает
//! паузу один период — после этого consumer гарантированно не читает ring.
//! На EOS-переходе ring уже пуст — `clear()` не вызывается вовсе, переход
//! происходит без паузы потока.
//!
//! ## Shutdown
//! `panic = "abort"` в release — на Drop не полагаемся: [`PlayerHandle::shutdown`]
//! отправляет `Shutdown`, ждёт ack-атомик и join'ит decode- и ticker-потоки.
//! Вызывается из `RunEvent::Exit` (задача 3.4).

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, OutputCallbackInfo, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use symphonia::core::units::{TimeBase, Timestamp};

use super::decoder::{DecodeStep, Decoder};
use super::preloader::{PreloadedTrack, Preloader};
use super::queue::{PlayerQueue, QueueItem, QueueSnapshot, RemoveOutcome};
use super::resampler::Resampler;
use super::ring::{SpscRing, CAPACITY};
use super::RepeatMode;
use crate::dsp::{
    compute_crossfade_frames, mix_crossfade_stereo, rg_target_gain, DspPipeline, DspState, RgGain,
};
use crate::dsp::vst::VstEngine;
use crate::dsp::spectrum::SpectrumAnalyzer;
#[cfg(test)]
use crate::dsp::EqMode;
#[cfg(test)]
use crate::dsp::ReplayGainMode;

/// Ёмкость командного канала (`SyncSender`, bounded).
const COMMAND_CHANNEL_CAPACITY: usize = 16;

/// Период опроса команд decode-потоком при активном декодере.
const COMMAND_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Период ticker-потока: обновление `position_ms` в snapshot.
const TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Длительность gain-рампа при смене громкости, мс (спека: 5–10 мс).
const GAIN_RAMP_MS: f64 = 10.0;

/// Минимальный запас свободного места в ring (сэмплов), при котором decode-поток
/// продолжает декодирование. Должен быть больше максимального выходного чанка
/// ресемплера, чтобы выход целиком помещался без частичной записи.
const RING_FILL_MARGIN_SAMPLES: usize = 4096;

/// Выдержка после паузы cpal-потока перед `ring.clear()`: за это время
/// завершается последний in-flight колбэк (период WASAPI ≤ 10 мс).
const CONSUMER_QUIESCE: Duration = Duration::from_millis(25);

/// Частота «виртуального устройства» в headless-режиме (без cpal-потока).
const VIRTUAL_DEVICE_RATE: u32 = 48_000;

/// Число каналов выходного потока (спека: стерео).
const OUTPUT_CHANNELS: u16 = 2;

/// Число каналов на входе ресемплера (декодер выдаёт стерео).
const RESAMPLER_CHANNELS: usize = 2;

/// Таймаут ожидания ack при shutdown.
const SHUTDOWN_ACK_TIMEOUT: Duration = Duration::from_millis(2000);

/// Шаг опроса ack-атомика при shutdown.
const SHUTDOWN_ACK_POLL: Duration = Duration::from_millis(5);

/// Порог частичного прослушивания при ручном переключении (Next/Prev):
/// отыграно не меньше — в канал событий уходит `TrackEnded{completed:false}`
/// для БД (partial-события «7 главных альбомов»); ниже порога — без события
/// (защита истории от скипов; пороги зафиксированы спекой фазы 3).
const PARTIAL_SWITCH_THRESHOLD_MS: i64 = 30_000;

// ---------------------------------------------------------------------------
// Публичные типы
// ---------------------------------------------------------------------------

/// Состояние воспроизведения (serde-контракт: `"playing" | "paused" | "stopped"`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackState {
    /// Трек играет.
    Playing,
    /// Пауза (позиция сохранена).
    Paused,
    /// Ничего не воспроизводится.
    Stopped,
}

/// Снимок состояния плеера для Tauri-команды `player_state`
/// (serde-контракт — camelCase).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    /// Состояние воспроизведения.
    pub state: PlaybackState,
    /// Идентификатор активного трека в БД (`None` — ничего не играет).
    pub track_id: Option<i64>,
    /// Позиция воспроизведения, мс (обрезана по длительности трека).
    pub position_ms: i64,
    /// Длительность активного трека, мс (0 — неизвестна).
    pub duration_ms: i64,
    /// Громкость, линейный коэффициент 0..1.
    pub volume: f32,
    /// Включён ли случайный порядок.
    pub shuffle: bool,
    /// Режим повтора.
    pub repeat: RepeatMode,
    /// Размер очереди.
    pub queue_len: usize,
    /// Позиция активного трека в порядке воспроизведения (`None` — нет активного).
    pub queue_pos: Option<usize>,
}

impl PlayerSnapshot {
    fn initial() -> Self {
        Self {
            state: PlaybackState::Stopped,
            track_id: None,
            position_ms: 0,
            duration_ms: 0,
            volume: 1.0,
            shuffle: false,
            repeat: RepeatMode::Off,
            queue_len: 0,
            queue_pos: None,
        }
    }
}

/// Команда плеера. Передаётся в decode-поток через `SyncSender` bounded 16.
#[derive(Debug)]
pub enum PlayerCommand {
    /// Заменить очередь и начать воспроизведение с `start_index`.
    Play { items: Vec<QueueItem>, start_index: usize },
    /// Заменить очередь, включить shuffle и перемешать все треки (включая первый).
    PlayShuffled { items: Vec<QueueItem> },
    /// Добавить треки в конец очереди без прерывания воспроизведения.
    Enqueue { items: Vec<QueueItem> },
    /// Вставить треки сразу после текущего («Воспроизвести следующим»).
    EnqueueNext { items: Vec<QueueItem> },
    /// Перейти к треку по позиции в текущем порядке очереди.
    PlayAt { index: usize },
    /// Удалить трек из очереди по позиции в текущем порядке.
    RemoveAt { index: usize },
    /// Переместить трек в очереди (drag-and-drop).
    MoveItem { from_index: usize, to_index: usize },
    /// Полностью очистить очередь и остановить воспроизведение.
    ClearQueue,
    /// Пауза.
    Pause,
    /// Продолжить воспроизведение.
    Resume,
    /// Остановить (очередь сохраняется).
    Stop,
    /// Перемотать активный трек, мс (клампится к [0, duration]).
    Seek { position_ms: i64 },
    /// Громкость, линейный коэффициент 0..1 (вне диапазона — клампится).
    SetVolume(f32),
    /// Случайный порядок вкл/выкл.
    SetShuffle(bool),
    /// Режим повтора.
    SetRepeat(RepeatMode),
    /// Ручной переход к следующему треку (конец очереди при repeat=Off — стоп).
    Next,
    /// Ручной переход к предыдущему треку (порог 3000 мс — рестарт).
    Prev,
    /// Остановить потоки и завершиться (ack + join — в [`PlayerHandle::shutdown`]).
    Shutdown,
}

/// Событие плеера для слоя Tauri (задача 3.4): EOF/ошибки трека.
///
/// `epoch` — значение счётчика очереди в момент события; приёмник
/// ([`PlayerHandle::take_event`]) доставляет события с epoch не ниже
/// watermark (`stale_below_epoch`): seek/смена очереди инвалидируют уже
/// отправленные сигналы, а переходы, бампящие epoch сами по себе
/// (EOS-автопереход, авто-skip), остаются доставляемыми.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    /// Трек доиграл до конца (естественный EOS или авто-skip после ошибки).
    TrackEnded {
        /// Epoch очереди в момент события.
        epoch: u64,
        /// Идентификатор трека.
        track_id: i64,
        /// Сколько было отыграно, мс.
        played_ms: i64,
        /// `true` — естественный конец трека; `false` — прерван ошибкой/skip'ом.
        completed: bool,
    },
    /// Ошибка открытия или декодирования файла (для события `track-error`).
    TrackError {
        /// Epoch очереди в момент события.
        epoch: u64,
        /// Идентификатор трека.
        track_id: i64,
        /// Описание ошибки.
        message: String,
    },
}

impl PlayerEvent {
    fn epoch(&self) -> u64 {
        match self {
            PlayerEvent::TrackEnded { epoch, .. } | PlayerEvent::TrackError { epoch, .. } => *epoch,
        }
    }
}

/// Ошибки плеера, не зависящие от конкретного трека.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerError {
    /// Системного устройства вывода нет.
    NoOutputDevice,
    /// Устройство есть, но поток открыть не удалось.
    DeviceInit(String),
}

impl fmt::Display for PlayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlayerError::NoOutputDevice => write!(f, "no output device available"),
            PlayerError::DeviceInit(message) => write!(f, "device init failed: {message}"),
        }
    }
}

impl std::error::Error for PlayerError {}

// ---------------------------------------------------------------------------
// Чистые функции расчёта позиции и громкости
// ---------------------------------------------------------------------------

/// Позиция воспроизведения, мс — чистая функция от целых счётчиков.
///
/// `seek_base_ms` — база после seek (`time_base.calc_time(actual_ts)` в мс;
/// после нового трека — 0); `played_frames` — кадры, отданные в устройство;
/// `output_delay_frames` — задержка ресемплера в кадрах устройства (вычитается,
/// насыщение у нуля); `device_rate` — частота устройства (0 → безопасный
/// fallback: вернуть базу без пересчёта).
pub fn position_ms(seek_base_ms: i64, played_frames: u64, output_delay_frames: u64, device_rate: u32) -> i64 {
    if device_rate == 0 {
        return seek_base_ms;
    }
    let effective_frames = played_frames.saturating_sub(output_delay_frames);
    let elapsed_ms = effective_frames.saturating_mul(1000) / u64::from(device_rate);
    seek_base_ms + i64::try_from(elapsed_ms).unwrap_or(0)
}

/// Обрезает позицию по длительности трека: инвариант спеки — позиция не уезжает
/// за конец трека (flush-тишина ресемплера и underrun не учитываются).
/// Неизвестная длительность (≤ 0) — обрезается только нижняя граница.
pub fn clamp_to_duration(position_ms: i64, duration_ms: i64) -> i64 {
    if duration_ms > 0 {
        position_ms.clamp(0, duration_ms)
    } else {
        position_ms.max(0)
    }
}

/// Целевой шаг gain-рампа на кадр: за [`GAIN_RAMP_MS`] мс — полный переход.
/// Нулевая частота устройства — мгновенный переход.
pub fn gain_step_for_rate(device_rate: u32) -> f32 {
    if device_rate == 0 {
        return 1.0;
    }
    let ramp_frames = (f64::from(device_rate) * GAIN_RAMP_MS / 1000.0).max(1.0);
    (1.0 / ramp_frames as f32) as f32
}

/// Линейный рамп громкости на один кадр: `current` приближается к `target`
/// максимум на `max_step`. Гарантирует значение в [0, 1]; вырожденный шаг
/// (≤ 0 / NaN) и нечисловая цель не зависают на промежуточном значении.
pub fn ramp_gain_toward(current: f32, target: f32, max_step: f32) -> f32 {
    // Нечисловая цель — мгновенная тишина, без пошагового спуска.
    if !target.is_finite() {
        return 0.0;
    }
    let target = target.clamp(0.0, 1.0);
    if !max_step.is_finite() || max_step <= 0.0 {
        return target;
    }
    if current < target {
        (current + max_step).min(target)
    } else {
        (current - max_step).max(target)
    }
}

/// Приводит громкость команды к допустимому диапазону [0, 1];
/// нечисловые значения трактуется как 0 (тишина), а не как паника.
fn normalize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Пересчёт `actual_ts` (тики time_base дорожки) в миллисекунды.
/// Без time_base или при переполнении — fallback на запрошенную позицию.
fn actual_ts_to_ms(actual_ts: u64, fallback_ms: i64, time_base: Option<TimeBase>) -> i64 {
    let Some(time_base) = time_base else {
        return fallback_ms;
    };
    let ticks = i64::try_from(actual_ts).unwrap_or(0);
    match time_base.calc_time(Timestamp::new(ticks)) {
        Some(time) => i64::try_from(time.as_millis()).unwrap_or(fallback_ms),
        None => fallback_ms,
    }
}

// ---------------------------------------------------------------------------
// Общее состояние (атомики + snapshot + ring)
// ---------------------------------------------------------------------------

/// Состояние, разделяемое decode-потоком, cpal-колбэком, ticker-потоком
/// и `PlayerHandle`.
struct Shared {
    /// Снимок состояния (serde-контракт для `player_state`).
    snap: RwLock<PlayerSnapshot>,
    /// Снимок очереди воспроизведения (serde-контракт для `get_queue` и `queue-changed`).
    queue_snap: RwLock<QueueSnapshot>,
    /// SPSC ring buffer: decode-поток — продюсер, колбэк — потребитель.
    ring: SpscRing,
    /// DSP-тракт (сейчас Bypass) — вызывается из колбэка.
    dsp: DspPipeline,
    /// Цепочка VST-эффектов (dsp/vst.rs): загрузка — командный поток,
    /// обработка — короткий try_lock в колбэке.
    vst: Mutex<VstEngine>,
    /// Спектроанализатор (dsp/spectrum.rs): decode-поток подмешивает сэмплы
    /// через try_lock; spectrum-поток читает готовые бины. Выключен —
    /// только атомарная проверка флага, декод-поток не блокируется.
    spectrum_enabled: AtomicBool,
    spectrum: Mutex<SpectrumAnalyzer>,
    /// Целевая громкость: биты f32, линейный 0..1.
    volume: AtomicU32,
    /// Зеркало epoch очереди — штамп событий из cpal error_callback
    /// и тестовый доступ (инвалидация событий — `stale_below_epoch`).
    epoch: AtomicU64,
    /// Watermark инвалидации событий: события с epoch ниже этого значения
    /// устарели. Бампается ТОЛЬКО при настоящей смене контекста прослушивания
    /// (set_queue в `handle_play`, note_seek в `handle_seek`) — авто-переходы
    /// (EOS-переход, авто-skip), бампящие epoch очереди, watermark не двигают.
    stale_below_epoch: AtomicU64,
    /// EOS декодера: все данные трека отданы в ring.
    eos: AtomicBool,
    /// База позиции после seek, мс (0 после нового трека).
    seek_base_ms: AtomicI64,
    /// Кадры, отданные в устройство (инкрементирует только колбэк).
    played_frames: AtomicU64,
    /// Частота устройства, Гц (0 — устройство ещё не открыто).
    device_rate: AtomicU32,
    /// Задержка ресемплера, кадров устройства.
    output_delay_frames: AtomicU64,
    /// Разрешение на работу data-колбэка (false → тишина без обращения к ring).
    callback_enabled: AtomicBool,
    /// Ack команды Shutdown.
    shutdown_ack: AtomicBool,
    /// Канал событий для слоя Tauri (задача 3.4).
    events: mpsc::Sender<PlayerEvent>,
    /// Число срабатываний кэша предзагрузки (только для тестов).
    #[cfg(test)]
    preload_hits: AtomicU64,
    /// Идентификатор готового предзагруженного трека, -1 если кэш пуст (только для тестов).
    #[cfg(test)]
    preload_ready_track_id: AtomicI64,
}

impl Shared {
    fn new(events: mpsc::Sender<PlayerEvent>) -> Self {
        Self {
            snap: RwLock::new(PlayerSnapshot::initial()),
            queue_snap: RwLock::new(QueueSnapshot::initial()),
            ring: SpscRing::new(),
            dsp: DspPipeline::new(),
            vst: Mutex::new(VstEngine::new()),
            spectrum_enabled: AtomicBool::new(false),
            spectrum: Mutex::new(SpectrumAnalyzer::new()),
            volume: AtomicU32::new(1.0f32.to_bits()),
            epoch: AtomicU64::new(0),
            stale_below_epoch: AtomicU64::new(0),
            eos: AtomicBool::new(false),
            seek_base_ms: AtomicI64::new(0),
            played_frames: AtomicU64::new(0),
            device_rate: AtomicU32::new(0),
            output_delay_frames: AtomicU64::new(0),
            callback_enabled: AtomicBool::new(false),
            shutdown_ack: AtomicBool::new(false),
            events,
            #[cfg(test)]
            preload_hits: AtomicU64::new(0),
            #[cfg(test)]
            preload_ready_track_id: AtomicI64::new(-1),
        }
    }
}

// ---------------------------------------------------------------------------
// Decode-поток
// ---------------------------------------------------------------------------

/// Активный плавный переход (equal-power crossfade) между текущим и следующим треком.
struct ActiveCrossfade {
    next_item: QueueItem,
    decoder: Decoder,
    resampler: Option<Resampler>,
    pending_input: Vec<f32>,
    incoming_output: Vec<f32>,
    incoming_eof: bool,
    outgoing_output: Vec<f32>,
    outgoing_eof: bool,
    total_frames: u64,
    mixed_frames: u64,
    incoming_duration_ms: i64,
    /// Гейн ReplayGain входящего трека (у уходящего — свой, в worker'е).
    rg: RgGain,
}

/// Владелец декодера/ресемплера/очереди. Живёт в выделенном потоке.
struct PlayerWorker {
    queue: PlayerQueue,
    preloader: Preloader,
    decoder: Option<Decoder>,
    resampler: Option<Resampler>,
    /// Кадры, ещё не отданные ресемплеру (ждут полной группы `input_frames_next`).
    pending_input: Vec<f32>,
    /// Готовые сэмплы, ещё не полностью записанные в ring (backpressure).
    pending_output: Vec<f32>,
    /// Скретч выхода `Decoder::next_chunk` (переиспользуется между пакетами).
    chunk_scratch: Vec<f32>,
    /// Сколько выходных стерео-кадров текущего трека уже декодировано (для старта кроссфейда).
    decoded_output_frames: u64,
    /// Активный плавный переход к следующему треку (если запущен).
    crossfade: Option<ActiveCrossfade>,
    /// Epoch, для которого открытие следующего трека для кроссфейда не удалось (чтобы не спамить).
    crossfade_failed_epoch: Option<u64>,
    stream: Option<Stream>,
    stream_playing: bool,
    device_rate: u32,
    duration_ms: i64,
    current_track_id: Option<i64>,
    state: PlaybackState,
    /// Epoch, для которого EOS уже обработан (guard от повторного срабатывания).
    handled_eos_epoch: Option<u64>,
    /// RG-гейны текущего трека (из QueueItem, заполняются при резолве из БД).
    rg_track_db: Option<f64>,
    rg_album_db: Option<f64>,
    /// Скалярный ReplayGain-гейн текущего трека с рампой (применяется к
    /// свежедекодированным сэмплам до ресемплера/кроссфейда).
    rg_gain: RgGain,
    shared: Arc<Shared>,
    cmd_rx: Receiver<PlayerCommand>,
    /// Открытие cpal-потока (prod); `None` — headless-режим (без устройства).
    opener: Option<Box<dyn FnMut() -> Result<(Stream, u32), PlayerError> + Send>>,
}

/// Коалесинг подряд идущих `PlayerCommand::Seek` в очереди команд:
/// оставляет только последний целевой таймкод, а первую не-Seek команду
/// возвращает в `pending` для немедленной обработки на следующей итерации.
fn coalesce_seek_command(
    command: PlayerCommand,
    cmd_rx: &Receiver<PlayerCommand>,
) -> (PlayerCommand, Option<PlayerCommand>) {
    match command {
        PlayerCommand::Seek { mut position_ms } => {
            let mut next_non_seek = None;
            while let Ok(next) = cmd_rx.try_recv() {
                match next {
                    PlayerCommand::Seek { position_ms: newer_ms } => {
                        position_ms = newer_ms;
                    }
                    other => {
                        next_non_seek = Some(other);
                        break;
                    }
                }
            }
            (PlayerCommand::Seek { position_ms }, next_non_seek)
        }
        other => (other, None),
    }
}

impl PlayerWorker {
    fn new(
        cmd_rx: Receiver<PlayerCommand>,
        shared: Arc<Shared>,
        opener: Option<Box<dyn FnMut() -> Result<(Stream, u32), PlayerError> + Send>>,
    ) -> Self {
        Self {
            queue: PlayerQueue::new(),
            preloader: Preloader::spawn(),
            decoder: None,
            resampler: None,
            pending_input: Vec::new(),
            pending_output: Vec::new(),
            chunk_scratch: Vec::new(),
            decoded_output_frames: 0,
            crossfade: None,
            crossfade_failed_epoch: None,
            stream: None,
            stream_playing: false,
            device_rate: 0,
            duration_ms: 0,
            current_track_id: None,
            state: PlaybackState::Stopped,
            handled_eos_epoch: None,
            rg_track_db: None,
            rg_album_db: None,
            rg_gain: RgGain::new(1.0, 0),
            shared,
            cmd_rx,
            opener,
        }
    }

    /// Главный цикл decode-потока. При отсутствии активного декодера блокируется
    /// в `recv` (без холостого опроса), иначе — `recv_timeout` + декодирование.
    fn run(mut self) {
        let mut pending_command: Option<PlayerCommand> = None;
        loop {
            let command = if let Some(command) = pending_command.take() {
                command
            } else if self.decoder.is_none() {
                match self.cmd_rx.recv() {
                    Ok(command) => command,
                    Err(_) => break, // PlayerHandle уничтожен
                }
            } else {
                match self.cmd_rx.recv_timeout(COMMAND_POLL_INTERVAL) {
                    Ok(command) => command,
                    Err(RecvTimeoutError::Timeout) => {
                        self.service_playback();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            };
            let (command, next_pending) = coalesce_seek_command(command, &self.cmd_rx);
            pending_command = next_pending;
            if self.handle_command(command) {
                break;
            }
            self.service_playback();
        }

        // Финальная пауза потока и остановка предзагрузчика — подстраховка.
        self.preloader.shutdown();
        if let Some(stream) = &self.stream {
            let _ = stream.pause();
        }
    }

    // -- команды -------------------------------------------------------------

    /// Обрабатывает команду; возвращает `true` — завершить поток.
    fn handle_command(&mut self, command: PlayerCommand) -> bool {
        match command {
            PlayerCommand::Play { items, start_index } => {
                self.handle_play(items, start_index);
                false
            }
            PlayerCommand::PlayShuffled { items } => {
                self.handle_play_shuffled(items);
                false
            }
            PlayerCommand::Enqueue { items } => {
                self.handle_enqueue(items);
                false
            }
            PlayerCommand::EnqueueNext { items } => {
                self.handle_enqueue_next(items);
                false
            }
            PlayerCommand::PlayAt { index } => {
                self.handle_play_at(index);
                false
            }
            PlayerCommand::RemoveAt { index } => {
                self.handle_remove_at(index);
                false
            }
            PlayerCommand::MoveItem { from_index, to_index } => {
                self.handle_move_item(from_index, to_index);
                false
            }
            PlayerCommand::ClearQueue => {
                self.handle_clear_queue();
                false
            }
            PlayerCommand::Pause => {
                self.handle_pause();
                false
            }
            PlayerCommand::Resume => {
                self.handle_resume();
                false
            }
            PlayerCommand::Stop => {
                self.handle_stop();
                false
            }
            PlayerCommand::Seek { position_ms } => {
                self.handle_seek(position_ms);
                false
            }
            PlayerCommand::SetVolume(volume) => {
                self.handle_set_volume(volume);
                false
            }
            PlayerCommand::SetShuffle(shuffle) => {
                self.queue.set_shuffle(shuffle);
                self.sync_queue_state();
                self.sync_preload();
                false
            }
            PlayerCommand::SetRepeat(mode) => {
                self.queue.set_repeat(mode);
                self.sync_queue_state();
                self.sync_preload();
                false
            }
            PlayerCommand::Next => {
                self.handle_next();
                false
            }
            PlayerCommand::Prev => {
                self.handle_prev();
                false
            }
            PlayerCommand::Shutdown => {
                self.preloader.shutdown();
                if let Some(stream) = &self.stream {
                    let _ = stream.pause();
                }
                self.stream_playing = false;
                self.shared.shutdown_ack.store(true, Ordering::Release);
                true
            }
        }
    }

    fn handle_play(&mut self, items: Vec<QueueItem>, start_index: usize) {
        self.queue.set_queue(items, start_index);
        self.sync_queue_state();
        // Новая очередь инвалидирует события прошлой сессии прослушивания.
        self.publish_event_watermark();
        match self.queue.current().cloned() {
            Some(item) => self.begin_track(item),
            None => self.finish_queue(0), // пустая очередь — ничего не играет
        }
    }

    fn handle_play_shuffled(&mut self, items: Vec<QueueItem>) {
        self.queue.set_queue_shuffled(items);
        self.sync_queue_state();
        self.publish_event_watermark();
        match self.queue.current().cloned() {
            Some(item) => self.begin_track(item),
            None => self.finish_queue(0),
        }
    }

    /// Добавляет треки в конец очереди (команда `enqueue`). Активное
    /// воспроизведение не прерывается; `PlayerQueue::enqueue` не трогает
    /// позицию и epoch.
    fn handle_enqueue(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        self.queue.enqueue(items);
        self.sync_queue_state();
        self.sync_preload();
    }

    /// Вставляет треки сразу после активного трека («Воспроизвести следующим»).
    fn handle_enqueue_next(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        self.queue.enqueue_next(items);
        self.sync_queue_state();
        self.sync_preload();
    }

    /// Переключается на трек по позиции в текущем порядке очереди.
    fn handle_play_at(&mut self, index: usize) {
        let played_ms = self.current_position_ms();
        let target = self.queue.jump_to_index(index);
        let Some(item) = target else {
            return;
        };
        if self.current_track_id.is_some() {
            // Шлём partial-событие только если реально уходим с игравшего трека.
            if played_ms >= PARTIAL_SWITCH_THRESHOLD_MS {
                let prev_epoch = self.queue.epoch().wrapping_sub(1);
                let track_id = self.current_track_id.unwrap_or(0);
                self.send_event(PlayerEvent::TrackEnded {
                    epoch: prev_epoch,
                    track_id,
                    played_ms,
                    completed: false,
                });
            }
        }
        self.sync_queue_state();
        self.begin_track(item);
    }

    /// Удаляет трек по позиции в текущем порядке очереди.
    fn handle_remove_at(&mut self, index: usize) {
        let played_ms = self.current_position_ms();
        let prev_epoch = self.queue.epoch();
        let prev_track_id = self.current_track_id;
        match self.queue.remove_at(index) {
            RemoveOutcome::OutOfBounds => {}
            RemoveOutcome::Removed => {
                self.sync_queue_state();
                self.sync_preload();
            }
            RemoveOutcome::CurrentRemoved(next_item) => {
                if let Some(track_id) = prev_track_id {
                    if played_ms >= PARTIAL_SWITCH_THRESHOLD_MS {
                        self.send_event(PlayerEvent::TrackEnded {
                            epoch: prev_epoch,
                            track_id,
                            played_ms,
                            completed: false,
                        });
                    }
                }
                self.sync_queue_state();
                match next_item {
                    Some(item) => self.begin_track(item),
                    None => self.finish_queue(0),
                }
            }
        }
    }

    /// Перемещает трек в очереди без прерывания текущего воспроизведения.
    fn handle_move_item(&mut self, from_index: usize, to_index: usize) {
        if self.queue.move_item(from_index, to_index) {
            self.sync_queue_state();
            self.sync_preload();
        }
    }

    /// Полностью очищает очередь и останавливает воспроизведение.
    fn handle_clear_queue(&mut self) {
        self.queue.clear();
        self.sync_queue_state();
        self.publish_event_watermark();
        self.finish_queue(0);
    }

    fn handle_pause(&mut self) {
        if self.state != PlaybackState::Playing || self.decoder.is_none() {
            return;
        }
        self.quiesce_consumer();
        let position_ms = self.current_position_ms();
        self.set_state(PlaybackState::Paused);
        self.write_snapshot(|snapshot| snapshot.position_ms = position_ms);
    }

    fn handle_resume(&mut self) {
        if self.state == PlaybackState::Paused && self.decoder.is_some() {
            self.resume_consumer(true);
            self.set_state(PlaybackState::Playing);
            return;
        }
        // После естественного окончания очереди (`finish_queue`) или `stop()`
        // декодер закрыт, но очередь сохранена: повторный Play перезапускает
        // текущий (или первый) трек вместо тихого no-op.
        if self.state == PlaybackState::Stopped && self.decoder.is_none() {
            if let Some(item) = self.queue.restart_or_start() {
                self.sync_queue_state();
                self.begin_track(item);
            }
        }
    }

    fn handle_stop(&mut self) {
        if self.state == PlaybackState::Stopped && self.decoder.is_none() {
            return;
        }
        self.invalidate_preload();
        self.quiesce_consumer();
        self.shared.ring.clear();
        self.shared.dsp.request_reset();
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.decoded_output_frames = 0;
        self.pending_input.clear();
        self.pending_output.clear();
        self.decoder = None;
        self.resampler = None;
        self.shared.eos.store(false, Ordering::Release);
        self.shared.seek_base_ms.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.handled_eos_epoch = None;
        self.duration_ms = 0;
        self.current_track_id = None;
        self.set_state(PlaybackState::Stopped);
        self.write_snapshot(|snapshot| {
            snapshot.track_id = None;
            snapshot.position_ms = 0;
            snapshot.duration_ms = 0;
            // Очередь сохраняется: queue_len/queue_pos не трогаем.
        });
    }

    fn handle_seek(&mut self, requested_ms: i64) {
        if self.decoder.is_none() {
            // После завершения очереди (Stopped) декодер закрыт, но очередь
            // сохранена: перемотка/клик по строке текста заново открывает
            // текущий трек в состоянии Paused на нужной позиции (без bump
            // watermark, чтобы не потерять TrackEnded только что доигравшего трека).
            if self.state == PlaybackState::Stopped {
                if let Some(item) = self.queue.restart_or_start() {
                    self.sync_queue_state();
                    self.begin_track_paused_at(item, requested_ms);
                }
            }
            return;
        }
        let target_ms = if self.duration_ms > 0 {
            requested_ms.clamp(0, self.duration_ms)
        } else {
            requested_ms.max(0)
        };
        let was_playing = self.state == PlaybackState::Playing;
        // Обязательство ревью 3.1: ring.clear() — только при остановленном
        // потребителе. Отключаем колбэк и ставим cpal-поток на паузу.
        self.quiesce_consumer();

        let (seek_result, time_base) = match self.decoder.as_mut() {
            Some(decoder) => (decoder.seek(target_ms), decoder.time_base()),
            None => return,
        };

        match seek_result {
            Ok(actual_ts) => {
                self.shared.ring.clear();
                self.shared.dsp.request_reset();
                self.crossfade = None;
                self.crossfade_failed_epoch = None;
                self.pending_input.clear();
                self.pending_output.clear();
                if let Some(resampler) = self.resampler.as_mut() {
                    resampler.reset();
                }
                let seek_base_ms = actual_ts_to_ms(actual_ts, target_ms, time_base);
                self.decoded_output_frames = (seek_base_ms.max(0) as u64)
                    .saturating_mul(u64::from(self.device_rate))
                    / 1000;
                self.shared.seek_base_ms.store(seek_base_ms, Ordering::Release);
                self.shared.played_frames.store(0, Ordering::Release);
                self.shared.eos.store(false, Ordering::Release);
                self.handled_eos_epoch = None;
                self.queue.note_seek();
                self.sync_queue_state();
                // Seek инвалидирует события текущего прослушивания.
                self.publish_event_watermark();
                self.write_snapshot(|snapshot| snapshot.position_ms = target_ms);
                self.resume_consumer(was_playing);
            }
            Err(err) => {
                // Seek не удался: продолжаем с прежней позиции (ring не очищался).
                self.resume_consumer(was_playing);
                let epoch = self.queue.epoch();
                let track_id = self.current_track_id.unwrap_or(0);
                self.send_event(PlayerEvent::TrackError {
                    epoch,
                    track_id,
                    message: format!("seek failed: {err}"),
                });
            }
        }
    }

    fn handle_set_volume(&mut self, volume: f32) {
        let clamped = normalize_volume(volume);
        self.shared.volume.store(clamped.to_bits(), Ordering::Release);
        self.write_snapshot(|snapshot| snapshot.volume = clamped);
    }

    /// Частичное прослушивание при ручном переключении: отыграно не меньше
    /// [`PARTIAL_SWITCH_THRESHOLD_MS`] — событие `TrackEnded{completed:false}`
    /// (решение «completed по 90% длительности» принимает слой записи БД).
    /// Шлётся ДО смены активного трека: событие штампуется epoch завершающегося
    /// прослушивания и остаётся доставляемым (watermark его не двигает).
    fn send_partial_on_switch(&mut self, played_ms: i64) {
        if played_ms < PARTIAL_SWITCH_THRESHOLD_MS {
            return;
        }
        let epoch = self.queue.epoch();
        let track_id = self.current_track_id.unwrap_or(0);
        self.send_event(PlayerEvent::TrackEnded {
            epoch,
            track_id,
            played_ms,
            completed: false,
        });
    }

    fn handle_next(&mut self) {
        if self.decoder.is_some() {
            let played_ms = self.current_position_ms();
            self.send_partial_on_switch(played_ms);
        }
        let next_item = self.queue.next();
        self.sync_queue_state();
        match next_item {
            Some(item) => self.begin_track(item),
            None => self.handle_stop(), // конец очереди при repeat=Off
        }
    }

    fn handle_prev(&mut self) {
        let current_ms = if self.decoder.is_some() {
            let ms = self.current_position_ms();
            // Рестарт (позиция > 3000 мс) — тоже завершившееся прослушивание:
            // partial-событие шлётся до queue.prev независимо от его исхода.
            self.send_partial_on_switch(ms);
            ms
        } else {
            // После finish_queue (Stopped) счётчики обнулены, но snapshot
            // хранит финальную позицию — по ней Prev перезапустит доигравший
            // сингл/последний трек вместо тихого no-op.
            self.shared
                .snap
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .position_ms
        };
        let prev_item = self.queue.prev(current_ms);
        self.sync_queue_state();
        if let Some(item) = prev_item {
            self.begin_track(item);
        }
    }

    // -- запуск трека и переходы ----------------------------------------------

    /// Целевой RG-гейн для текущего трека по актуальному режиму DSP/Bypass.
    fn rg_target_for_current(&self) -> f32 {
        rg_target_gain(
            self.shared.dsp.replay_gain_mode(),
            self.shared.dsp.bypass(),
            self.rg_track_db,
            self.rg_album_db,
        )
    }

    /// Готовит RG-состояние под старт трека `item`: запоминает гейны трека и
    /// перенацеливает рампу на новый гейн (`current` сохраняется для
    /// бесшовного перехода между треками).
    fn prepare_track_rg(&mut self, item: &QueueItem) {
        self.rg_track_db = item.rg_track_gain_db;
        self.rg_album_db = item.rg_album_gain_db;
        self.rg_gain.target = self.rg_target_for_current();
    }

    /// Запускает трек (и пропускает битые файлы). Вызывается из Play/Next/Prev/
    /// EOS-перехода; при запуске очищает ring (с остановкой колбэка).
    fn begin_track(&mut self, first_item: QueueItem) {
        self.prepare_track_rg(&first_item);
        if let Err(err) = self.ensure_stream() {
            let epoch = self.queue.epoch();
            let track_id = first_item.track_id;
            self.send_event(PlayerEvent::TrackError {
                epoch,
                track_id,
                message: err.to_string(),
            });
            self.finish_queue(0);
            return;
        }

        self.quiesce_consumer();
        self.shared.ring.clear();
        self.shared.dsp.request_reset();
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.decoded_output_frames = 0;
        self.pending_input.clear();
        self.pending_output.clear();
        self.shared.eos.store(false, Ordering::Release);
        self.handled_eos_epoch = None;

        // Цепочка авто-skip: битые файлы пропускаются до первого открывшегося.
        // Кап по числу неудач защищает от вечного цикла skip'ов при repeat=One/All.
        let failure_cap = self.queue.len().max(1);
        let mut failures = 0usize;
        let mut cursor = Some(first_item);
        let mut opened: Option<(Decoder, QueueItem)> = None;

        while let Some(item) = cursor {
            if let Some(preloaded) = self.preloader.take_ready(&item, self.device_rate) {
                #[cfg(test)]
                self.shared.preload_hits.fetch_add(1, Ordering::Relaxed);
                self.activate_preloaded(preloaded, true);
                return;
            }
            match Decoder::open(&item.path) {
                Ok(decoder) => {
                    opened = Some((decoder, item));
                    break;
                }
                Err(err) => {
                    let epoch = self.queue.epoch();
                    self.send_event(PlayerEvent::TrackError {
                        epoch,
                        track_id: item.track_id,
                        message: err.to_string(),
                    });
                    failures += 1;
                    let next_item = self.queue.advance_on_eos();
                    self.sync_queue_state();
                    cursor = next_item;
                    if failures >= failure_cap {
                        break;
                    }
                }
            }
        }

        match opened {
            Some((decoder, item)) => self.activate_decoder(decoder, item),
            None => {
                self.decoder = None;
                self.resampler = None;
                let played_ms = self.current_position_ms();
                self.finish_queue(played_ms);
            }
        }
    }

    /// Открывает трек в состоянии `Paused` на позиции `requested_ms` (используется
    /// при перемотке из `Stopped` после завершения очереди). Не двигает
    /// `stale_below_epoch`, чтобы не отбросить `TrackEnded` прошлого трека.
    fn begin_track_paused_at(&mut self, item: QueueItem, requested_ms: i64) {
        self.prepare_track_rg(&item);
        if let Err(err) = self.ensure_stream() {
            let epoch = self.queue.epoch();
            self.send_event(PlayerEvent::TrackError {
                epoch,
                track_id: item.track_id,
                message: err.to_string(),
            });
            self.finish_queue(0);
            return;
        }

        self.quiesce_consumer();
        self.shared.ring.clear();
        self.shared.dsp.request_reset();
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.decoded_output_frames = 0;
        self.pending_input.clear();
        self.pending_output.clear();
        self.shared.eos.store(false, Ordering::Release);
        self.handled_eos_epoch = None;

        let mut decoder = match Decoder::open(&item.path) {
            Ok(decoder) => decoder,
            Err(err) => {
                let epoch = self.queue.epoch();
                self.send_event(PlayerEvent::TrackError {
                    epoch,
                    track_id: item.track_id,
                    message: err.to_string(),
                });
                self.finish_queue(0);
                return;
            }
        };

        let duration_ms = if item.duration_ms > 0 {
            item.duration_ms
        } else {
            decoder.duration_ms()
        };
        let target_ms = if duration_ms > 0 {
            requested_ms.clamp(0, duration_ms)
        } else {
            requested_ms.max(0)
        };

        let (seek_base_ms, effective_pos) = match decoder.seek(target_ms) {
            Ok(actual_ts) => (
                actual_ts_to_ms(actual_ts, target_ms, decoder.time_base()),
                target_ms,
            ),
            Err(_) => (0, 0),
        };

        let track_rate = decoder.sample_rate();
        let resampler = Resampler::new(track_rate, self.device_rate, RESAMPLER_CHANNELS)
            .ok()
            .flatten();
        let delay_frames = resampler
            .as_ref()
            .map(|resampler| resampler.output_delay() as u64)
            .unwrap_or(0);

        self.decoder = Some(decoder);
        self.resampler = resampler;
        self.shared
            .output_delay_frames
            .store(delay_frames, Ordering::Release);
        self.shared
            .seek_base_ms
            .store(seek_base_ms, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.shared.eos.store(false, Ordering::Release);
        self.duration_ms = duration_ms;
        self.current_track_id = Some(item.track_id);
        self.set_state(PlaybackState::Paused);

        let queue_len = self.queue.len();
        let queue_pos = self.queue.position();
        self.write_snapshot(|snapshot| {
            snapshot.track_id = Some(item.track_id);
            snapshot.duration_ms = duration_ms;
            snapshot.position_ms = effective_pos;
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
        });

        self.sync_preload();
    }

    /// Активирует предзагруженный трек: выставляет готовый декодер/ресемплер,
    /// немедленно заливает преддекодированный буфер в ring и запускает
    /// предзагрузку следующего трека. При `resume_stream == false` используется
    /// для бесшовного EOS-перехода без паузы cpal-потока и без `ring.clear()`.
    fn activate_preloaded(&mut self, mut preloaded: PreloadedTrack, resume_stream: bool) {
        // RG: преддекодированные буферы не проходят через поточную рампу —
        // применяем целевой гейн нового трека мгновенно, затем настраиваем
        // рампу дальнейшего декодирования (current сохраняется от прошлого
        // трека для бесшовного перехода).
        self.prepare_track_rg(&preloaded.item);
        let mut settled = RgGain::settled(self.rg_gain.target, self.device_rate);
        settled.apply_settled(&mut preloaded.pending_input);
        settled.apply_settled(&mut preloaded.initial_output);

        let duration_ms = if preloaded.item.duration_ms > 0 {
            preloaded.item.duration_ms
        } else {
            preloaded.decoder.duration_ms()
        };
        let delay_frames = preloaded
            .resampler
            .as_ref()
            .map(|resampler| resampler.output_delay() as u64)
            .unwrap_or(0);

        self.decoder = Some(preloaded.decoder);
        self.resampler = preloaded.resampler;
        self.pending_input = preloaded.pending_input;
        self.decoded_output_frames = (preloaded.initial_output.len() / RESAMPLER_CHANNELS) as u64;
        self.pending_output = preloaded.initial_output;
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.shared.output_delay_frames.store(delay_frames, Ordering::Release);
        self.shared.seek_base_ms.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.handled_eos_epoch = None;
        self.duration_ms = duration_ms;
        self.current_track_id = Some(preloaded.item.track_id);
        self.set_state(PlaybackState::Playing);

        let queue_len = self.queue.len();
        let queue_pos = self.queue.position();
        self.write_snapshot(|snapshot| {
            snapshot.track_id = Some(preloaded.item.track_id);
            snapshot.duration_ms = duration_ms;
            snapshot.position_ms = 0;
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
        });

        // Заливаем преддекодированный буфер в ring ДО установки eos и старта
        // потребителя: колбэк сразу получает валидный PCM без underrun.
        self.flush_pending_output();
        self.shared.eos.store(preloaded.eof_reached, Ordering::Release);

        if resume_stream {
            self.resume_consumer(true);
        }
        self.sync_preload();
    }

    /// Активирует открытый декодер: ресемплер, сброс счётчиков, snapshot.
    fn activate_decoder(&mut self, decoder: Decoder, item: QueueItem) {
        self.prepare_track_rg(&item);
        let duration_ms = if item.duration_ms > 0 { item.duration_ms } else { decoder.duration_ms() };
        let track_rate = decoder.sample_rate();
        self.decoder = Some(decoder);

        // Ошибка конструирования ресемплера → bypass: частоты валидны, тракт
        // продолжит работу (решение зафиксировано: надёжность важнее темпа
        // на экзотических конфигурациях частот).
        let resampler = Resampler::new(track_rate, self.device_rate, RESAMPLER_CHANNELS)
            .ok()
            .flatten();
        let delay_frames = resampler
            .as_ref()
            .map(|resampler| resampler.output_delay() as u64)
            .unwrap_or(0);
        self.resampler = resampler;
        self.decoded_output_frames = 0;
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.shared.output_delay_frames.store(delay_frames, Ordering::Release);
        self.shared.seek_base_ms.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.shared.eos.store(false, Ordering::Release);
        self.duration_ms = duration_ms;
        self.current_track_id = Some(item.track_id);
        self.set_state(PlaybackState::Playing);

        let queue_len = self.queue.len();
        let queue_pos = self.queue.position();
        self.write_snapshot(|snapshot| {
            snapshot.track_id = Some(item.track_id);
            snapshot.duration_ms = duration_ms;
            snapshot.position_ms = 0;
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
        });

        self.resume_consumer(true);
        self.sync_preload();
    }

    /// Естественный конец трека: событие, авто-переход по очереди.
    fn handle_eos(&mut self) {
        let epoch = self.queue.epoch();
        self.handled_eos_epoch = Some(epoch);
        let (track_id, played_ms) = self.current_track_context();
        self.send_event(PlayerEvent::TrackEnded {
            epoch,
            track_id,
            played_ms,
            completed: true,
        });
        let next_item = self.queue.advance_on_eos();
        self.sync_queue_state();
        match next_item {
            Some(item) => {
                // Бесшовный EOS-переход: ring уже пуст, поток играет,
                // предзагруженный трек активируется без паузы и без ring.clear().
                if self.shared.ring.is_empty() && self.state == PlaybackState::Playing {
                    if let Some(preloaded) = self.preloader.take_ready(&item, self.device_rate) {
                        #[cfg(test)]
                        self.shared.preload_hits.fetch_add(1, Ordering::Relaxed);
                        self.activate_preloaded(preloaded, false);
                        return;
                    }
                }
                self.begin_track(item);
            }
            None => self.finish_queue(played_ms),
        }
    }

    /// Ошибка декодирования: события + авто-skip к следующему треку.
    fn on_track_error(&mut self, message: String) {
        let epoch = self.queue.epoch();
        let (track_id, played_ms) = self.current_track_context();
        self.send_event(PlayerEvent::TrackError {
            epoch,
            track_id,
            message,
        });
        self.send_event(PlayerEvent::TrackEnded {
            epoch,
            track_id,
            played_ms,
            completed: false,
        });
        let next_item = self.queue.advance_on_eos();
        self.sync_queue_state();
        match next_item {
            Some(item) => self.begin_track(item),
            None => self.finish_queue(played_ms),
        }
    }

    /// Очередь исчерпана: стоп, декодер закрыт, snapshot приведён к Stopped.
    fn finish_queue(&mut self, played_ms: i64) {
        self.invalidate_preload();
        self.decoder = None;
        self.resampler = None;
        self.quiesce_consumer();
        self.shared.ring.clear();
        self.shared.dsp.request_reset();
        self.crossfade = None;
        self.crossfade_failed_epoch = None;
        self.decoded_output_frames = 0;
        self.pending_input.clear();
        self.pending_output.clear();
        self.shared.eos.store(false, Ordering::Release);
        self.shared.seek_base_ms.store(0, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.handled_eos_epoch = None;
        self.duration_ms = 0;
        self.current_track_id = None;
        self.rg_track_db = None;
        self.rg_album_db = None;
        self.rg_gain = RgGain::new(1.0, self.device_rate);
        self.set_state(PlaybackState::Stopped);

        let queue_len = self.queue.len();
        let queue_pos = self.queue.position();
        self.write_snapshot(|snapshot| {
            snapshot.track_id = None;
            snapshot.position_ms = played_ms;
            snapshot.duration_ms = 0;
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
        });
    }

    // -- сервис декодирования --------------------------------------------------

    /// Очередной шаг сервиса: выталкивает готовый выход в ring и декодирует
    /// новые пакеты, пока есть место. EOS-переход — только при осушенном ring.
    fn service_playback(&mut self) {
        if self.decoder.is_none() {
            return;
        }
        self.poll_preload();
        if self.shared.eos.load(Ordering::Acquire) {
            // На паузе потребитель стоит — EOS-переход откладывается до Resume.
            if self.state == PlaybackState::Paused {
                return;
            }
            // Хвост трека, не поместившийся в ring при финализации, доталкиваем:
            // иначе потребитель осушит ring, а хвост так и не будет отдан.
            if !self.pending_output.is_empty() {
                self.flush_pending_output();
            }
            if self.shared.ring.is_empty() && self.pending_output.is_empty() {
                let epoch = self.queue.epoch();
                if self.handled_eos_epoch != Some(epoch) {
                    self.handle_eos();
                }
            }
            return;
        }

        loop {
            if !self.pending_output.is_empty() {
                self.flush_pending_output();
                if !self.pending_output.is_empty() {
                    // Ring полон: ждём потребителя, команды обработаются в цикле run().
                    break;
                }
            }
            if self.shared.eos.load(Ordering::Acquire) {
                break;
            }
            let free = CAPACITY.saturating_sub(self.shared.ring.len());
            if free < RING_FILL_MARGIN_SAMPLES {
                break;
            }
            self.maybe_start_crossfade();
            if !self.decode_and_push_one() {
                break;
            }
        }
    }

    /// Декодирует один пакет; `false` — конец потока (eos выставлен) или ошибка.
    fn decode_and_push_one(&mut self) -> bool {
        if self.crossfade.is_some() {
            return self.step_crossfade();
        }
        let step = match self.decoder.as_mut() {
            Some(decoder) => decoder.next_chunk(&mut self.chunk_scratch),
            None => return false,
        };
        match step {
            Ok(DecodeStep::Chunk) => {
                self.feed_chunk();
                true
            }
            Ok(DecodeStep::End) => {
                self.finalize_track_tail();
                false
            }
            Err(err) => {
                self.on_track_error(err.to_string());
                false
            }
        }
    }

    /// Прогоняет свежедекодированный чанк через ресемплер (или bypass) и
    /// дописывает во `pending_output` для последующей записи в ring.
    fn feed_chunk(&mut self) {
        // RG: гейн применяется к свежедекодированным сэмплам ДО ресемплера,
        // поэтому resampler-выход и bypass-ветка уже ослаблены/усилены.
        self.rg_gain.target = self.rg_target_for_current();
        self.rg_gain.apply(&mut self.chunk_scratch);
        let before = self.pending_output.len();
        if self.resampler.is_none() {
            // Bypass: декодер уже выдаёт стерео на частоте устройства.
            self.pending_output.extend_from_slice(&self.chunk_scratch);
            self.decoded_output_frames +=
                ((self.pending_output.len() - before) / RESAMPLER_CHANNELS) as u64;
            return;
        }
        self.pending_input.extend_from_slice(&self.chunk_scratch);
        loop {
            let need_frames = match self.resampler.as_ref() {
                Some(resampler) => resampler.input_frames_next(),
                None => return,
            };
            let have_frames = self.pending_input.len() / RESAMPLER_CHANNELS;
            if have_frames < need_frames {
                break;
            }
            let group_len = need_frames * RESAMPLER_CHANNELS;
            let outcome = match self.resampler.as_mut() {
                Some(resampler) => resampler.process(&self.pending_input[..group_len]),
                None => return,
            };
            match outcome {
                Ok(out) => self.pending_output.extend_from_slice(&out),
                Err(err) => {
                    let message = err.to_string();
                    self.pending_input.clear();
                    self.on_track_error(message);
                    return;
                }
            }
            self.pending_input.drain(..group_len);
        }
        self.decoded_output_frames +=
            (self.pending_output.len().saturating_sub(before) / RESAMPLER_CHANNELS) as u64;
    }

    /// Конец потока: частичный хвост + flush ресемплера (бюджет output_delay
    /// внутри — flush-тишина в ring не попадает), затем eos-атомик.
    fn finalize_track_tail(&mut self) {
        let before = self.pending_output.len();
        let mut error_message: Option<String> = None;

        if let Some(resampler) = self.resampler.as_mut() {
            let avail_frames = self.pending_input.len() / RESAMPLER_CHANNELS;
            if avail_frames > 0 {
                match resampler.process_partial(&self.pending_input, avail_frames) {
                    Ok(out) => self.pending_output.extend_from_slice(&out),
                    Err(err) => error_message = Some(err.to_string()),
                }
            }
            self.pending_input.clear();
        }

        if error_message.is_none() {
            if let Some(resampler) = self.resampler.as_mut() {
                match resampler.flush() {
                    Ok(tail) => self.pending_output.extend_from_slice(&tail),
                    Err(err) => error_message = Some(err.to_string()),
                }
            }
        }

        self.decoded_output_frames +=
            (self.pending_output.len().saturating_sub(before) / RESAMPLER_CHANNELS) as u64;

        if let Some(message) = error_message {
            self.on_track_error(message);
            return;
        }
        self.flush_pending_output();
        self.shared.eos.store(true, Ordering::Release);
    }

    /// Проверяет, пора ли начать плавный переход (Crossfade) к следующему треку.
    fn maybe_start_crossfade(&mut self) {
        if self.crossfade.is_some()
            || self.device_rate == 0
            || self.shared.eos.load(Ordering::Acquire)
            || self.crossfade_failed_epoch == Some(self.queue.epoch())
        {
            return;
        }
        let cf_frames = compute_crossfade_frames(
            self.shared.dsp.crossfade_sec(),
            self.duration_ms,
            self.device_rate,
        );
        if cf_frames == 0 {
            return;
        }
        let total_track_frames = (self.duration_ms.max(0) as u64)
            .saturating_mul(u64::from(self.device_rate))
            / 1000;
        let start_at = total_track_frames.saturating_sub(cf_frames);
        if self.decoded_output_frames < start_at {
            return;
        }
        let Some(next_item) = self.queue.peek_next().cloned() else {
            return;
        };

        let active = if let Some(mut preloaded) = self.preloader.take_ready(&next_item, self.device_rate)
        {
            #[cfg(test)]
            self.shared.preload_hits.fetch_add(1, Ordering::Relaxed);
            // RG входящего: преддекодированные буферы гейним мгновенно.
            let incoming_target = rg_target_gain(
                self.shared.dsp.replay_gain_mode(),
                self.shared.dsp.bypass(),
                preloaded.item.rg_track_gain_db,
                preloaded.item.rg_album_gain_db,
            );
            let mut settled = RgGain::settled(incoming_target, self.device_rate);
            settled.apply_settled(&mut preloaded.pending_input);
            settled.apply_settled(&mut preloaded.initial_output);
            let incoming_duration_ms = if preloaded.item.duration_ms > 0 {
                preloaded.item.duration_ms
            } else {
                preloaded.decoder.duration_ms()
            };
            ActiveCrossfade {
                next_item: preloaded.item,
                decoder: preloaded.decoder,
                resampler: preloaded.resampler,
                pending_input: preloaded.pending_input,
                incoming_output: preloaded.initial_output,
                incoming_eof: preloaded.eof_reached,
                outgoing_output: Vec::new(),
                outgoing_eof: false,
                total_frames: cf_frames,
                mixed_frames: 0,
                incoming_duration_ms,
                rg: RgGain::settled(incoming_target, self.device_rate),
            }
        } else {
            let Ok(decoder) = Decoder::open(&next_item.path) else {
                // Битый следующий трек не прерывает текущий — на EOS сработает авто-skip.
                self.crossfade_failed_epoch = Some(self.queue.epoch());
                return;
            };
            let incoming_duration_ms = if next_item.duration_ms > 0 {
                next_item.duration_ms
            } else {
                decoder.duration_ms()
            };
            let resampler =
                Resampler::new(decoder.sample_rate(), self.device_rate, RESAMPLER_CHANNELS)
                    .ok()
                    .flatten();
            let incoming_target = rg_target_gain(
                self.shared.dsp.replay_gain_mode(),
                self.shared.dsp.bypass(),
                next_item.rg_track_gain_db,
                next_item.rg_album_gain_db,
            );
            ActiveCrossfade {
                next_item,
                decoder,
                resampler,
                pending_input: Vec::new(),
                incoming_output: Vec::new(),
                incoming_eof: false,
                outgoing_output: Vec::new(),
                outgoing_eof: false,
                total_frames: cf_frames,
                mixed_frames: 0,
                incoming_duration_ms,
                rg: RgGain::settled(incoming_target, self.device_rate),
            }
        };

        self.crossfade = Some(active);
    }

    /// Декодирует один пакет пары `(decoder, resampler)` в `out_buf`. Возвращает `true`, если достигнут EOF.
    ///
    /// `rg` применяется к свежедекодированному чанку до ресемплера: для
    /// уходящего трека это гейн текущего трека, для входящего — своя рампа
    /// (`ActiveCrossfade::rg`), ведь у треков в кроссфейде разные гейны.
    fn decode_stream_chunk(
        decoder: &mut Decoder,
        resampler: &mut Option<Resampler>,
        pending_input: &mut Vec<f32>,
        chunk_scratch: &mut Vec<f32>,
        out_buf: &mut Vec<f32>,
        rg: &mut RgGain,
    ) -> bool {
        match decoder.next_chunk(chunk_scratch) {
            Ok(DecodeStep::Chunk) => {
                rg.apply(chunk_scratch);
                if let Some(rs) = resampler.as_mut() {
                    pending_input.extend_from_slice(chunk_scratch);
                    loop {
                        let need_frames = rs.input_frames_next();
                        let have_frames = pending_input.len() / RESAMPLER_CHANNELS;
                        if have_frames < need_frames {
                            break;
                        }
                        let group_len = need_frames * RESAMPLER_CHANNELS;
                        match rs.process(&pending_input[..group_len]) {
                            Ok(out) => out_buf.extend_from_slice(&out),
                            Err(_) => {
                                pending_input.clear();
                                return true;
                            }
                        }
                        pending_input.drain(..group_len);
                    }
                } else {
                    out_buf.extend_from_slice(chunk_scratch);
                }
                false
            }
            Ok(DecodeStep::End) => {
                if let Some(rs) = resampler.as_mut() {
                    let avail_frames = pending_input.len() / RESAMPLER_CHANNELS;
                    if avail_frames > 0 {
                        if let Ok(out) = rs.process_partial(pending_input, avail_frames) {
                            out_buf.extend_from_slice(&out);
                        }
                    }
                    pending_input.clear();
                    if let Ok(tail) = rs.flush() {
                        out_buf.extend_from_slice(&tail);
                    }
                }
                true
            }
            // Ошибка декодирования трактуется как EOF: кроссфейд корректно
            // завершится чуть раньше (уходящий трек отыгран, входящий уже
            // миксуется), отдельный track-error не эмитится — это осознанный
            // компромисс, чтобы не прерывать звучание посреди кроссфейда.
            Err(_) => true,
        }
    }

    /// Выполняет один шаг микширования активного кроссфейда и завершает его по достижении `total_frames`.
    fn step_crossfade(&mut self) -> bool {
        let Some(mut cf) = self.crossfade.take() else {
            return false;
        };

        // Поддекодируем уходящий трек (его гейн — rg_gain worker'а).
        if !cf.outgoing_eof && cf.outgoing_output.len() < RING_FILL_MARGIN_SAMPLES {
            self.rg_gain.target = self.rg_target_for_current();
            if let Some(decoder) = self.decoder.as_mut() {
                cf.outgoing_eof = Self::decode_stream_chunk(
                    decoder,
                    &mut self.resampler,
                    &mut self.pending_input,
                    &mut self.chunk_scratch,
                    &mut cf.outgoing_output,
                    &mut self.rg_gain,
                );
            } else {
                cf.outgoing_eof = true;
            }
        }

        // Поддекодируем входящий трек (целевой гейн перечитываем каждый шаг:
        // смена режима/Bypass во время кроссфейда плавно догоняется рампой).
        if !cf.incoming_eof && cf.incoming_output.len() < RING_FILL_MARGIN_SAMPLES {
            cf.rg.target = rg_target_gain(
                self.shared.dsp.replay_gain_mode(),
                self.shared.dsp.bypass(),
                cf.next_item.rg_track_gain_db,
                cf.next_item.rg_album_gain_db,
            );
            cf.incoming_eof = Self::decode_stream_chunk(
                &mut cf.decoder,
                &mut cf.resampler,
                &mut cf.pending_input,
                &mut self.chunk_scratch,
                &mut cf.incoming_output,
                &mut cf.rg,
            );
        }

        let remaining = cf.total_frames.saturating_sub(cf.mixed_frames) as usize;
        let out_frames = cf.outgoing_output.len() / RESAMPLER_CHANNELS;
        let in_frames = cf.incoming_output.len() / RESAMPLER_CHANNELS;

        let mix_frames = if cf.outgoing_eof && out_frames == 0 {
            0
        } else if cf.incoming_eof && in_frames == 0 {
            out_frames.min(remaining)
        } else {
            out_frames.min(in_frames).min(remaining)
        };

        if mix_frames > 0 {
            cf.mixed_frames = mix_crossfade_stereo(
                &cf.outgoing_output,
                &cf.incoming_output,
                &mut self.pending_output,
                cf.mixed_frames,
                cf.total_frames,
                mix_frames,
            );
            let consumed_samples = mix_frames * RESAMPLER_CHANNELS;
            let drain_out = consumed_samples.min(cf.outgoing_output.len());
            let drain_in = consumed_samples.min(cf.incoming_output.len());
            cf.outgoing_output.drain(..drain_out);
            cf.incoming_output.drain(..drain_in);
            self.decoded_output_frames += mix_frames as u64;
        }

        let finished = cf.mixed_frames >= cf.total_frames
            || (cf.outgoing_eof && cf.outgoing_output.is_empty());

        if finished {
            self.finish_crossfade(cf);
            return true;
        }

        self.crossfade = Some(cf);
        true
    }

    /// Завершает кроссфейд: отправляет `TrackEnded` для старого трека, переключает очередь
    /// и делает входящий трек активным без остановки cpal-потока.
    fn finish_crossfade(&mut self, cf: ActiveCrossfade) {
        let epoch = self.queue.epoch();
        let old_track_id = self.current_track_id.unwrap_or(0);
        let played_ms = self.duration_ms.max(self.current_position_ms());
        self.send_event(PlayerEvent::TrackEnded {
            epoch,
            track_id: old_track_id,
            played_ms,
            completed: true,
        });

        let _ = self.queue.advance_on_eos();
        self.sync_queue_state();

        let new_delay = cf
            .resampler
            .as_ref()
            .map(|r| r.output_delay() as u64)
            .unwrap_or(0);
        let leftover_incoming_frames = (cf.incoming_output.len() / RESAMPLER_CHANNELS) as u64;

        self.decoder = Some(cf.decoder);
        self.resampler = cf.resampler;
        self.pending_input = cf.pending_input;
        self.pending_output.extend_from_slice(&cf.incoming_output);

        let ring_frames = (self.shared.ring.len() / RESAMPLER_CHANNELS) as u64;
        // pending_output тоже ещё не воспроизведён: кадры дойдут до кольцевого
        // буфера позже, поэтому их нужно вычесть вместе с ring_frames, иначе
        // позиция в UI прыгнет вперёд на величину буфера.
        let pending_frames = (self.pending_output.len() / RESAMPLER_CHANNELS) as u64;
        let seek_base_ms = if self.device_rate > 0 {
            let effective = cf
                .mixed_frames
                .saturating_sub(ring_frames)
                .saturating_sub(pending_frames);
            ((effective.saturating_mul(1000)) / u64::from(self.device_rate)) as i64
        } else {
            0
        };

        self.shared.output_delay_frames.store(new_delay, Ordering::Release);
        self.shared.seek_base_ms.store(seek_base_ms, Ordering::Release);
        self.shared.played_frames.store(0, Ordering::Release);
        self.shared.eos.store(cf.incoming_eof, Ordering::Release);
        self.decoded_output_frames = cf.mixed_frames.saturating_add(leftover_incoming_frames);
        self.handled_eos_epoch = None;
        self.crossfade_failed_epoch = None;
        self.duration_ms = cf.incoming_duration_ms;
        self.current_track_id = Some(cf.next_item.track_id);
        // RG: входящий трек становится текущим — его гейн-состояние переезжает
        // в worker (буферы cf.incoming_output уже погейнены).
        self.rg_track_db = cf.next_item.rg_track_gain_db;
        self.rg_album_db = cf.next_item.rg_album_gain_db;
        self.rg_gain = cf.rg;
        self.set_state(PlaybackState::Playing);

        let queue_len = self.queue.len();
        let queue_pos = self.queue.position();
        self.write_snapshot(|snapshot| {
            snapshot.track_id = Some(cf.next_item.track_id);
            snapshot.duration_ms = cf.incoming_duration_ms;
            snapshot.position_ms = clamp_to_duration(seek_base_ms, cf.incoming_duration_ms);
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
        });

        self.sync_preload();
    }

    /// Пишет `pending_output` в ring до первой неудачи (ring полон);
    /// возвращает `true`, если вытолкнуто всё.
    fn flush_pending_output(&mut self) -> bool {
        // Спектроанализатор: подмешиваем всё, что уходит в выходной тракт
        // (здесь проходит и кроссфейд — это последний пункт перед ring).
        // try_lock: занятый анализатор пропускает кусок, декод не блокируется.
        if self.shared.spectrum_enabled.load(Ordering::Relaxed) {
            if let Ok(mut analyzer) = self.shared.spectrum.try_lock() {
                analyzer.push_interleaved(&self.pending_output);
                analyzer.compute_if_due(self.device_rate, Instant::now());
            }
        }
        let total = self.pending_output.len();
        let mut pushed = 0usize;
        while pushed < total {
            let written = self.shared.ring.push_slice(&self.pending_output[pushed..]);
            if written == 0 {
                break;
            }
            pushed += written;
        }
        self.pending_output.drain(..pushed);
        self.pending_output.is_empty()
    }

    // -- служебное --------------------------------------------------------------

    /// Открывает cpal-поток лениво (первая Play). В headless-режиме поток
    /// не открывается, частота устройства — виртуальная константа.
    fn ensure_stream(&mut self) -> Result<(), PlayerError> {
        if self.stream.is_some() {
            return Ok(());
        }
        match self.opener.as_mut() {
            Some(opener) => {
                let (stream, device_rate) = opener()?;
                self.stream = Some(stream);
                self.device_rate = device_rate;
                self.shared.device_rate.store(device_rate, Ordering::Release);
                Ok(())
            }
            None => {
                if self.device_rate == 0 {
                    self.device_rate = VIRTUAL_DEVICE_RATE;
                    self.shared.device_rate.store(VIRTUAL_DEVICE_RATE, Ordering::Release);
                }
                Ok(())
            }
        }
    }

    /// Останавливает потребителя ring перед `clear()`: отключает колбэк gate'ом,
    /// ставит cpal-поток на паузу и выдерживает паузу один период.
    fn quiesce_consumer(&mut self) {
        self.shared.callback_enabled.store(false, Ordering::Release);
        if self.stream.is_some() && self.stream_playing {
            if let Some(stream) = &self.stream {
                let _ = stream.pause();
            }
            self.stream_playing = false;
            thread::sleep(CONSUMER_QUIESCE);
        }
    }

    /// Включает потребителя обратно: gate, затем (опционально) `stream.play()`.
    fn resume_consumer(&mut self, play: bool) {
        if play {
            if let Some(stream) = &self.stream {
                let _ = stream.play();
            }
            self.stream_playing = true;
        }
        self.shared.callback_enabled.store(true, Ordering::Release);
    }

    /// Текущая позиция (чистая функция от атомиков), обрезанная по длительности.
    fn current_position_ms(&self) -> i64 {
        let played_frames = self.shared.played_frames.load(Ordering::Acquire);
        let seek_base_ms = self.shared.seek_base_ms.load(Ordering::Acquire);
        let delay_frames = self.shared.output_delay_frames.load(Ordering::Acquire);
        let device_rate = self.shared.device_rate.load(Ordering::Acquire);
        clamp_to_duration(
            position_ms(seek_base_ms, played_frames, delay_frames, device_rate),
            self.duration_ms,
        )
    }

    fn current_track_context(&self) -> (i64, i64) {
        (self.current_track_id.unwrap_or(0), self.current_position_ms())
    }

    /// Синхронизирует фоновую предзагрузку с текущим следующим треком очереди.
    fn sync_preload(&mut self) {
        if self.decoder.is_none() || self.device_rate == 0 {
            self.invalidate_preload();
            return;
        }
        let next_item = self.queue.peek_next().cloned();
        if let Some(cf) = &self.crossfade {
            let matches_next = next_item
                .as_ref()
                .is_some_and(|item| item.track_id == cf.next_item.track_id);
            if !matches_next {
                self.crossfade = None;
            }
        }
        self.preloader.request(next_item.as_ref(), self.device_rate);
        self.publish_preload_state_for_tests();
    }

    /// Неблокирующе забирает результат фоновой предзагрузки.
    fn poll_preload(&mut self) {
        self.preloader.poll();
        self.publish_preload_state_for_tests();
    }

    /// Инвалидирует кэш предзагрузки.
    fn invalidate_preload(&mut self) {
        self.preloader.invalidate();
        self.publish_preload_state_for_tests();
    }

    #[cfg(test)]
    fn publish_preload_state_for_tests(&self) {
        let ready_id = self.preloader.ready_track_id().unwrap_or(-1);
        self.shared
            .preload_ready_track_id
            .store(ready_id, Ordering::Release);
    }

    #[cfg(not(test))]
    fn publish_preload_state_for_tests(&self) {}

    /// Синхронизирует `epoch`, `queue_snap` и поля очереди в `PlayerSnapshot`.
    fn sync_queue_state(&mut self) {
        self.shared.epoch.store(self.queue.epoch(), Ordering::Release);
        let queue_snapshot = self.queue.snapshot();
        let queue_len = queue_snapshot.track_ids.len();
        let queue_pos = queue_snapshot.current_index;
        let shuffle = queue_snapshot.shuffle;
        let repeat = queue_snapshot.repeat;
        {
            let mut slot = self
                .shared
                .queue_snap
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *slot = queue_snapshot;
        }
        self.write_snapshot(|snapshot| {
            snapshot.queue_len = queue_len;
            snapshot.queue_pos = queue_pos;
            snapshot.shuffle = shuffle;
            snapshot.repeat = repeat;
        });
    }

    /// Поднимает watermark инвалидации событий до текущего epoch очереди.
    /// Вызывается ТОЛЬКО в двух точках настоящей инвалидации — `handle_play`
    /// (после `set_queue`) и `handle_seek` (после `note_seek`): переходы,
    /// бампящие epoch сами по себе (EOS-переход, авто-skip), watermark не
    /// двигают, иначе их собственные `TrackEnded`/`TrackError` стали бы
    /// недоставляемыми (блокер ревью 3.3).
    fn publish_event_watermark(&self) {
        self.shared
            .stale_below_epoch
            .store(self.queue.epoch(), Ordering::Release);
    }

    fn send_event(&self, event: PlayerEvent) {
        // Unbounded-канал; приёмник живёт в PlayerHandle. Ошибка возможна
        // только при уничтоженном приёмнике — событие потерять нечему.
        let _ = self.shared.events.send(event);
    }

    fn set_state(&mut self, state: PlaybackState) {
        self.state = state;
        self.write_snapshot(|snapshot| snapshot.state = state);
    }

    fn write_snapshot(&self, update: impl FnOnce(&mut PlayerSnapshot)) {
        let mut snapshot = self
            .shared
            .snap
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        update(&mut snapshot);
    }
}

// ---------------------------------------------------------------------------
// cpal-поток
// ---------------------------------------------------------------------------

/// Строит фабрику cpal-потока: ленивое открытие WASAPI при первой Play.
/// Один Stream на время жизни приложения; error_callback — только сигнал.
fn build_cpal_opener(shared: Arc<Shared>) -> Box<dyn FnMut() -> Result<(Stream, u32), PlayerError> + Send> {
    Box::new(move || {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(PlayerError::NoOutputDevice)?;
        let supported = device
            .default_output_config()
            .map_err(|err| PlayerError::DeviceInit(err.to_string()))?;
        let device_rate = supported.sample_rate();
        let config = StreamConfig {
            channels: OUTPUT_CHANNELS,
            sample_rate: device_rate,
            buffer_size: BufferSize::Default,
        };

        let callback_shared = Arc::clone(&shared);
        let gain_step = gain_step_for_rate(device_rate);
        // Текущее значение рампа и состояния Biquad-фильтров живут в колбэке (FnMut):
        // только колбэк их изменяет, из realtime-пути блокировок и аллокаций нет.
        let mut gain_current: f32 = 0.0;
        let mut dsp_processor = callback_shared.dsp.create_processor(device_rate);
        // VST-движок должен знать частоту устройства до первого колбэка
        // (командный поток мог создать движок раньше открытия устройства).
        if let Ok(mut engine) = shared.vst.try_lock() {
            engine.set_sample_rate(device_rate);
        }
        let data_callback = move |data: &mut [f32], _info: &OutputCallbackInfo| {
            if !callback_shared.callback_enabled.load(Ordering::Acquire) {
                return;
            }
            let _ = callback_shared.ring.pop_slice(data);
            dsp_processor.process_in_place(data, &callback_shared.dsp);
            // VST-цепочка после EQ: короткий try_lock — занятый движок
            // пропускает кадр, а не блокирует аудиопоток.
            if let Ok(mut engine) = callback_shared.vst.try_lock() {
                engine.process(data);
            }
            let target = f32::from_bits(callback_shared.volume.load(Ordering::Relaxed));
            for frame_samples in data.chunks_exact_mut(usize::from(OUTPUT_CHANNELS)) {
                gain_current = ramp_gain_toward(gain_current, target, gain_step);
                for sample in frame_samples.iter_mut() {
                    *sample = (*sample * gain_current).clamp(-1.0, 1.0);
                }
            }
            let frames = data.len() / usize::from(OUTPUT_CHANNELS);
            callback_shared
                .played_frames
                .fetch_add(frames as u64, Ordering::Relaxed);
        };

        let error_shared = Arc::clone(&shared);
        let error_callback = move |err: cpal::Error| {
            let track_id = error_shared
                .snap
                .read()
                .ok()
                .and_then(|snapshot| snapshot.track_id);
            let _ = error_shared.events.send(PlayerEvent::TrackError {
                epoch: error_shared.epoch.load(Ordering::Acquire),
                track_id: track_id.unwrap_or(0),
                message: format!("audio stream error: {err}"),
            });
        };

        let stream = device
            .build_output_stream::<f32, _, _>(config, data_callback, error_callback, None)
            .map_err(|err| PlayerError::DeviceInit(err.to_string()))?;
        Ok((stream, device_rate))
    })
}

// ---------------------------------------------------------------------------
// Ticker-поток
// ---------------------------------------------------------------------------

/// Обновляет `position_ms` в snapshot раз в 100 мс — только в Playing.
/// Никаких emit из realtime-пути: cpal-колбэк в этом не участвует.
fn ticker_loop(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    loop {
        thread::sleep(TICK_INTERVAL);
        if stop.load(Ordering::Acquire) {
            break;
        }
        let is_playing = {
            let snapshot = shared.snap.read().unwrap_or_else(|poisoned| poisoned.into_inner());
            snapshot.state == PlaybackState::Playing
        };
        if !is_playing {
            continue;
        }
        let played_frames = shared.played_frames.load(Ordering::Relaxed);
        let seek_base_ms = shared.seek_base_ms.load(Ordering::Relaxed);
        let delay_frames = shared.output_delay_frames.load(Ordering::Relaxed);
        let device_rate = shared.device_rate.load(Ordering::Relaxed);
        let duration_ms = {
            let snapshot = shared.snap.read().unwrap_or_else(|poisoned| poisoned.into_inner());
            snapshot.duration_ms
        };
        let position = clamp_to_duration(
            position_ms(seek_base_ms, played_frames, delay_frames, device_rate),
            duration_ms,
        );
        let mut snapshot = shared.snap.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        // Пишем только позицию: состояние могло смениться, его не трогаем.
        snapshot.position_ms = position;
    }
}

// ---------------------------------------------------------------------------
// Публичный хэндл
// ---------------------------------------------------------------------------

/// Публичный API плеера для слоя команд (задача 3.4). `Send + Sync + Clone` —
/// подходит для `app.manage(PlayerHandle)`.
///
/// Клонирование разделяет один командный канал и один приёмник событий через
/// `Arc`: emitter-поток (3.4) получает собственный клон и остаётся
/// ЕДИНСТВЕННЫМ потребителем [`PlayerHandle::take_event`]; `shutdown`
/// идемпотентен (join-хэндлы под `Mutex<Option<_>>`, берутся один раз).
///
/// ВАЖНО (release: `panic = "abort"`): при завершении приложения обязан быть
/// вызван [`PlayerHandle::shutdown`] — на Drop деструкторы не рассчитывают.
#[derive(Clone)]
pub struct PlayerHandle {
    inner: Arc<PlayerHandleInner>,
}

/// Общие части всех клонов [`PlayerHandle`].
struct PlayerHandleInner {
    cmd: SyncSender<PlayerCommand>,
    events: Mutex<Receiver<PlayerEvent>>,
    shared: Arc<Shared>,
    decode_thread: Mutex<Option<JoinHandle<()>>>,
    ticker_thread: Mutex<Option<JoinHandle<()>>>,
    ticker_stop: Arc<AtomicBool>,
}

impl PlayerHandle {
    /// Создаёт плеер с реальным аудиовыходом (поток откроется лениво при Play).
    pub fn spawn() -> Self {
        Self::build(false)
    }

    /// Headless-вариант для тестов: без cpal-устройства, «виртуальный» тракт.
    #[cfg(test)]
    pub(crate) fn spawn_headless() -> Self {
        Self::build(true)
    }

    fn build(virtual_audio: bool) -> Self {
        let (cmd, cmd_rx) = mpsc::sync_channel(COMMAND_CHANNEL_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel();
        let shared = Arc::new(Shared::new(event_tx));

        let opener: Option<Box<dyn FnMut() -> Result<(Stream, u32), PlayerError> + Send>> =
            if virtual_audio { None } else { Some(build_cpal_opener(Arc::clone(&shared))) };

        let worker = PlayerWorker::new(cmd_rx, Arc::clone(&shared), opener);
        let decode_thread = spawn_thread("mmplayer-decode", Arc::clone(&shared), move || worker.run());

        let ticker_stop = Arc::new(AtomicBool::new(false));
        let ticker_shared = Arc::clone(&shared);
        let ticker_stop_clone = Arc::clone(&ticker_stop);
        let ticker_thread = spawn_thread("mmplayer-ticker", shared.clone(), move || {
            ticker_loop(ticker_shared, ticker_stop_clone)
        });

        Self {
            inner: Arc::new(PlayerHandleInner {
                cmd,
                events: Mutex::new(event_rx),
                shared,
                decode_thread: Mutex::new(decode_thread),
                ticker_thread: Mutex::new(ticker_thread),
                ticker_stop,
            }),
        }
    }

    /// Заменяет очередь и начинает воспроизведение.
    pub fn play(&self, items: Vec<QueueItem>, start_index: usize) {
        let _ = self.inner.cmd.send(PlayerCommand::Play { items, start_index });
    }

    /// Заменяет очередь, включает shuffle, перемешивает все треки и запускает с 0.
    pub fn play_shuffled(&self, items: Vec<QueueItem>) {
        let _ = self.inner.cmd.send(PlayerCommand::PlayShuffled { items });
    }

    /// Добавляет треки в конец очереди (воспроизведение не прерывается).
    pub fn enqueue(&self, items: Vec<QueueItem>) {
        let _ = self.inner.cmd.send(PlayerCommand::Enqueue { items });
    }

    /// Вставляет треки сразу после активного трека («Воспроизвести следующим»).
    pub fn enqueue_next(&self, items: Vec<QueueItem>) {
        let _ = self.inner.cmd.send(PlayerCommand::EnqueueNext { items });
    }

    /// Переключается на трек по позиции в текущем порядке очереди.
    pub fn play_at(&self, index: usize) {
        let _ = self.inner.cmd.send(PlayerCommand::PlayAt { index });
    }

    /// Удаляет трек из очереди по позиции в текущем порядке.
    pub fn remove_at(&self, index: usize) {
        let _ = self.inner.cmd.send(PlayerCommand::RemoveAt { index });
    }

    /// Перемещает трек в очереди (drag-and-drop).
    pub fn move_item(&self, from_index: usize, to_index: usize) {
        let _ = self.inner.cmd.send(PlayerCommand::MoveItem { from_index, to_index });
    }

    /// Полностью очищает очередь и останавливает воспроизведение.
    pub fn clear_queue(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::ClearQueue);
    }

    pub fn pause(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Pause);
    }

    pub fn resume(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Resume);
    }

    pub fn stop(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Stop);
    }

    /// Перемотка, мс (клампится к [0, duration] в decode-потоке).
    pub fn seek(&self, position_ms: i64) {
        let _ = self.inner.cmd.send(PlayerCommand::Seek { position_ms });
    }

    /// Громкость: атомик обновляется немедленно (рамп в колбэке подхватит),
    /// команда синхронизирует snapshot.
    pub fn set_volume(&self, volume: f32) {
        let clamped = normalize_volume(volume);
        self.inner.shared.volume.store(clamped.to_bits(), Ordering::Release);
        let _ = self.inner.cmd.send(PlayerCommand::SetVolume(clamped));
    }

    /// Обновляет параметры DSP-пайплайна (10-полосный EQ, Preamp, Bypass) lock-free.
    /// Возвращает нормализованное состояние.
    pub fn set_dsp_state(&self, state: DspState) -> DspState {
        self.inner.shared.dsp.apply_state(state)
    }

    /// Возвращает текущее состояние DSP-пайплайна.
    pub fn dsp_state(&self) -> DspState {
        self.inner.shared.dsp.state()
    }

    /// Доступ к VST-движку (загрузка DLL, параметры, синхронизация цепочки —
    /// всё из командного потока). Блокировка не дрочит аудио: cpal-колбэк
    /// работает через try_lock и при занятом движке пропускает кадр.
    pub fn vst_engine(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::dsp::vst::VstEngine> {
        self.inner.shared.vst.lock().unwrap_or_else(|poisoned| {
            // Отравление возможно только при панике в process; движок
            // обрабатывает данные без паник, поэтому просто забираем guard.
            poisoned.into_inner()
        })
    }

    pub fn set_shuffle(&self, shuffle: bool) {
        let _ = self.inner.cmd.send(PlayerCommand::SetShuffle(shuffle));
    }

    /// Включает/выключает спектроанализатор: decode-поток подмешивает сэмплы
    /// и пересчитывает спектр, spectrum-поток эмитит событие `spectrum`.
    pub fn set_spectrum_enabled(&self, enabled: bool) {
        self.inner.shared.spectrum_enabled.store(enabled, Ordering::Release);
    }

    /// Включён ли спектроанализатор.
    pub fn spectrum_enabled(&self) -> bool {
        self.inner.shared.spectrum_enabled.load(Ordering::Acquire)
    }

    /// Снимок последних бинов спектра (дБ), пустой вектор до первого расчёта.
    pub fn spectrum_bins(&self) -> Vec<f32> {
        match self.inner.shared.spectrum.try_lock() {
            Ok(analyzer) => analyzer.bins_db().to_vec(),
            Err(_) => Vec::new(),
        }
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        let _ = self.inner.cmd.send(PlayerCommand::SetRepeat(mode));
    }

    pub fn next_track(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Next);
    }

    pub fn prev_track(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Prev);
    }

    /// Снимок состояния (клон под lock).
    pub fn snapshot(&self) -> PlayerSnapshot {
        self.inner
            .shared
            .snap
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Снимок очереди воспроизведения (клон под lock, аудиопоток не блокируется).
    pub fn queue_snapshot(&self) -> QueueSnapshot {
        self.inner
            .shared
            .queue_snap
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Забирает очередное событие (EOS/ошибка) с watermark-инвалидацией:
    /// доставляется первое событие с `epoch >= stale_below_epoch`; события
    /// ниже watermark дрейнируются (удаляются из канала) и пропускаются.
    ///
    /// Почему watermark, а не строгое равенство epoch: переходы, которые
    /// сами бампят epoch (`TrackEnded` перед `advance_on_eos`, `TrackError`
    /// перед авто-skip в `begin_track`), к моменту чтения всегда несут
    /// прошлый epoch — фильтр по равенству терял бы их для всех треков
    /// с преемником (тихая потеря play-history). Инвалидация осмыслена
    /// только при настоящей смене контекста прослушивания — новая очередь
    /// (`play`) и seek (`note_seek`); только эти две точки бампят watermark.
    ///
    /// ОБЯЗАТЕЛЬСТВО ревью 3.3/3.4: единственный потребитель — emitter-поток
    /// слоя Tauri, владеющий клоном хэндла; остальные вызовы допустимы
    /// только в headless-тестах.
    pub fn take_event(&self) -> Option<PlayerEvent> {
        let receiver = self
            .inner
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let stale_below_epoch = self.inner.shared.stale_below_epoch.load(Ordering::Acquire);
        loop {
            let event = receiver.try_recv().ok()?;
            if event.epoch() >= stale_below_epoch {
                return Some(event);
            }
            // Событие ниже watermark устарело: выбрасываем его из канала
            // (дрен) и смотрим следующее — иначе канал забьётся stale-событиями.
        }
    }

    /// Graceful-завершение: команда Shutdown → ack-атомик → join потоков.
    /// Вызывать из `RunEvent::Exit` (задача 3.4); повторный вызов безопасен
    /// (клоны хэндла разделяют join-слоты под `Mutex<Option<_>>`).
    pub fn shutdown(&self) {
        let _ = self.inner.cmd.send(PlayerCommand::Shutdown);
        let deadline = Instant::now() + SHUTDOWN_ACK_TIMEOUT;
        while Instant::now() < deadline && !self.inner.shared.shutdown_ack.load(Ordering::Acquire) {
            thread::sleep(SHUTDOWN_ACK_POLL);
        }
        if let Some(handle) = self
            .inner
            .decode_thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = handle.join();
        }
        self.inner.ticker_stop.store(true, Ordering::Release);
        if let Some(handle) = self
            .inner
            .ticker_thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }

    /// Текущий epoch очереди — только для тестов epoch-инвалидации.
    #[cfg(test)]
    pub(crate) fn epoch_for_tests(&self) -> u64 {
        self.inner.shared.epoch.load(Ordering::Acquire)
    }

    /// Число переходов, использовавших предзагруженный трек (только для тестов).
    #[cfg(test)]
    pub(crate) fn preload_hits_for_tests(&self) -> u64 {
        self.inner.shared.preload_hits.load(Ordering::Acquire)
    }

    /// Идентификатор готового предзагруженного трека, или `None` (только для тестов).
    #[cfg(test)]
    pub(crate) fn preloaded_track_id_for_tests(&self) -> Option<i64> {
        let id = self.inner.shared.preload_ready_track_id.load(Ordering::Acquire);
        if id >= 0 { Some(id) } else { None }
    }
}

/// Запускает именованный поток; при неудаче сообщает через канал событий.
fn spawn_thread<F>(name: &str, shared: Arc<Shared>, body: F) -> Option<JoinHandle<()>>
where
    F: FnOnce() + Send + 'static,
{
    match thread::Builder::new().name(name.to_owned()).spawn(body) {
        Ok(handle) => Some(handle),
        Err(err) => {
            let _ = shared.events.send(PlayerEvent::TrackError {
                epoch: 0,
                track_id: 0,
                message: format!("thread '{name}' spawn failed: {err}"),
            });
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    const TEST_SAMPLE_RATE: u32 = 48_000;
    const TEST_FRAMES: usize = 48_000; // 1 секунда звука
    const WAIT_TIMEOUT: Duration = Duration::from_secs(5);
    const WAIT_STEP: Duration = Duration::from_millis(5);

    // -- фикстуры --------------------------------------------------------------

    /// WAV-фикстура (44-байтный RIFF + PCM16 стерео) — та же схема, что в тестах
    /// decoder.rs (его помощник приватен).
    fn write_wav_fixture(file_name: &str) -> PathBuf {
        let sample_rate = TEST_SAMPLE_RATE;
        let frames = TEST_FRAMES;
        let path = std::env::temp_dir().join(file_name);
        let data_len = (frames * 2 * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);

        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // формат: PCM
        bytes.extend_from_slice(&2u16.to_le_bytes()); // стерео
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

    fn good_item(track_id: i64, path: PathBuf) -> QueueItem {
        QueueItem {
            track_id,
            path,
            duration_ms: 1000,
            rg_track_gain_db: None,
            rg_album_gain_db: None,
        }
    }

    /// Фикстура с ФАЗОСОВМЕСТНЫМ стерео (L = R): обычная anti-phase фикстура
    /// в моно-миксе спектроанализатора (L+R)/2 даёт тишину.
    fn write_aligned_wav_fixture(file_name: &str) -> PathBuf {
        let sample_rate = TEST_SAMPLE_RATE;
        let frames = TEST_FRAMES;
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
            let value = (t * 1000.0 * 2.0 * std::f32::consts::PI).sin() * 0.5;
            bytes.extend_from_slice(&((value * 32767.0) as i16).to_le_bytes());
            bytes.extend_from_slice(&((value * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(&path, bytes).expect("фикстура должна записываться");
        path
    }

    fn missing_item(track_id: i64, suffix: &str) -> QueueItem {
        QueueItem {
            track_id,
            path: PathBuf::from(format!("mmplayer_missing_{suffix}.wav")),
            duration_ms: 1000,
            rg_track_gain_db: None,
            rg_album_gain_db: None,
        }
    }

    /// Элемент очереди с большой длительностью в БД: проверка partial-порога
    /// переключения (30 с) — позиция в headless-режиме задаётся напрямую через
    /// `played_frames` и не должна обрезаться длительностью фиксстуры.
    fn long_item(track_id: i64, path: PathBuf) -> QueueItem {
        QueueItem {
            track_id,
            path,
            duration_ms: 300_000,
            rg_track_gain_db: None,
            rg_album_gain_db: None,
        }
    }

    /// Ожидание перехода snapshot'а в целевое состояние с таймаутом.
    fn wait_for_state(handle: &PlayerHandle, target: PlaybackState) -> PlayerSnapshot {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            let snapshot = handle.snapshot();
            if snapshot.state == target {
                return snapshot;
            }
            assert!(
                Instant::now() < deadline,
                "состояние {target:?} не достигнуто; текущее: {snapshot:?}"
            );
            thread::sleep(WAIT_STEP);
        }
    }

    /// Ожидание произвольного условия с таймаутом.
    fn wait_until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while !predicate() {
            assert!(Instant::now() < deadline, "условие не выполнено за таймаут");
            thread::sleep(WAIT_STEP);
        }
    }

    /// Ожидание очередного события с таймаутом (для случаев, когда за
    /// событием не следует наблюдаемая смена состояния — напр. рестарт prev).
    fn wait_for_event(handle: &PlayerHandle) -> PlayerEvent {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            if let Some(event) = handle.take_event() {
                return event;
            }
            assert!(Instant::now() < deadline, "событие не доставлено за таймаут");
            thread::sleep(WAIT_STEP);
        }
    }

    // -- (c) чистая функция позиции ---------------------------------------------

    #[test]
    fn position_ms_calculates_from_counters() {
        // Ровно секунда кадров на 48 кГц.
        assert_eq!(position_ms(0, 48_000, 0, 48_000), 1000);
        // База seek плюс отыгранные кадры.
        assert_eq!(position_ms(500, 24_000, 0, 48_000), 1000);
        // Задержка ресемплера вычитается с насыщением у нуля.
        assert_eq!(position_ms(0, 1_000, 2_000, 48_000), 0);
        assert_eq!(position_ms(300, 49_000, 1_000, 48_000), 1300);
        // Нулевая частота устройства — безопасный fallback.
        assert_eq!(position_ms(700, 5_000, 0, 0), 700);
    }

    #[test]
    fn clamp_to_duration_bounds_position() {
        assert_eq!(clamp_to_duration(1500, 1000), 1000);
        assert_eq!(clamp_to_duration(-5, 1000), 0);
        assert_eq!(clamp_to_duration(500, 1000), 500);
        // Неизвестная длительность — только нижняя граница.
        assert_eq!(clamp_to_duration(500, 0), 500);
    }

    // -- (d) gain ramp -----------------------------------------------------------

    #[test]
    fn gain_step_matches_ramp_window() {
        // 10 мс при 48 кГц = 480 кадров → шаг 1/480.
        let step = gain_step_for_rate(TEST_SAMPLE_RATE);
        let expected = 1.0 / (TEST_SAMPLE_RATE as f64 * GAIN_RAMP_MS / 1000.0) as f32;
        assert!((step - expected).abs() < 1e-9);
        // Нулевая частота — мгновенный переход.
        assert_eq!(gain_step_for_rate(0), 1.0);
    }

    #[test]
    fn ramp_gain_toward_converges_up_within_ramp_window() {
        let step = gain_step_for_rate(TEST_SAMPLE_RATE);
        let ramp_frames = (TEST_SAMPLE_RATE as f64 * GAIN_RAMP_MS / 1000.0) as usize;
        let mut current = 0.0f32;
        let mut frames_to_target = 0usize;
        while current < 1.0 {
            current = ramp_gain_toward(current, 1.0, step);
            frames_to_target += 1;
            assert!(
                frames_to_target <= ramp_frames + 1,
                "рамп должен укладываться в ~{ramp_frames} кадров, занято {frames_to_target}"
            );
        }
        assert_eq!(current, 1.0);
    }

    #[test]
    fn ramp_gain_toward_converges_down_monotonically() {
        let step = gain_step_for_rate(TEST_SAMPLE_RATE);
        let mut current = 1.0f32;
        let mut previous = current;
        let mut frames_to_target = 0usize;
        while current > 0.0 {
            current = ramp_gain_toward(current, 0.0, step);
            assert!(current <= previous, "спад громкости должен быть монотонным");
            previous = current;
            frames_to_target += 1;
            assert!(frames_to_target <= 481, "спад затянулся: {frames_to_target} кадров");
        }
        assert_eq!(current, 0.0);
    }

    #[test]
    fn ramp_gain_toward_handles_degenerate_inputs() {
        // Вырожденный шаг — мгновенный переход к цели, без зависаний.
        assert_eq!(ramp_gain_toward(0.2, 0.8, 0.0), 0.8);
        assert_eq!(ramp_gain_toward(0.2, 0.8, f32::NAN), 0.8);
        // Нечисловая цель → 0.
        assert_eq!(ramp_gain_toward(0.2, f32::NAN, 0.01), 0.0);
        // Цель вне диапазона клампится.
        assert_eq!(ramp_gain_toward(0.5, 2.0, 0.1), 0.6);
        assert_eq!(ramp_gain_toward(0.5, -2.0, 0.1), 0.4);
        // Цель равна текущему — значение стабильно.
        assert_eq!(ramp_gain_toward(0.5, 0.5, 0.1), 0.5);
    }

    // -- команды управления очередью ---------------------------------------------

    #[test]
    fn queue_commands_update_snapshot_and_playback() {
        let wav = write_wav_fixture("mmplayer_player_queue_cmds.wav");
        let handle = PlayerHandle::spawn_headless();

        let initial = vec![
            good_item(1, wav.clone()),
            good_item(2, wav.clone()),
            good_item(3, wav.clone()),
        ];
        handle.play(initial, 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_until(|| handle.queue_snapshot().track_ids == vec![1, 2, 3]);
        assert_eq!(handle.queue_snapshot().current_index, Some(0));

        // enqueue_next: вставляет сразу после текущего (индекс 1).
        handle.enqueue_next(vec![good_item(10, wav.clone())]);
        wait_until(|| handle.queue_snapshot().track_ids == vec![1, 10, 2, 3]);
        assert_eq!(handle.queue_snapshot().current_index, Some(0));
        assert_eq!(handle.snapshot().track_id, Some(1));

        // move_item: перенос последнего трека (3) на позицию 0 сдвигает current_index на 1.
        handle.move_item(3, 0);
        wait_until(|| handle.queue_snapshot().track_ids == vec![3, 1, 10, 2]);
        assert_eq!(handle.queue_snapshot().current_index, Some(1));
        assert_eq!(handle.snapshot().track_id, Some(1));

        // play_at: переключение на индекс 2 (трек 10).
        handle.play_at(2);
        wait_until(|| handle.snapshot().track_id == Some(10));
        assert_eq!(handle.queue_snapshot().current_index, Some(2));

        // remove_at (неактивный трек 0): текущий (10) остаётся активным, индекс 1.
        handle.remove_at(0);
        wait_until(|| handle.queue_snapshot().track_ids == vec![1, 10, 2]);
        assert_eq!(handle.queue_snapshot().current_index, Some(1));
        assert_eq!(handle.snapshot().track_id, Some(10));

        // remove_at (активный трек 1): переключается на следующий (2).
        handle.remove_at(1);
        wait_until(|| handle.snapshot().track_id == Some(2));
        assert_eq!(handle.queue_snapshot().track_ids, vec![1, 2]);
        assert_eq!(handle.queue_snapshot().current_index, Some(1));

        // clear_queue: очищает очередь и останавливает воспроизведение.
        handle.clear_queue();
        let stopped = wait_for_state(&handle, PlaybackState::Stopped);
        assert_eq!(stopped.track_id, None);
        assert_eq!(stopped.queue_len, 0);
        assert_eq!(stopped.queue_pos, None);
        assert!(handle.queue_snapshot().track_ids.is_empty());

        handle.shutdown();
        let _ = std::fs::remove_file(&wav);
    }

    /// Спектроанализатор: при включённом флаге decode-поток подмешивает
    /// выходные сэмплы, и бины оживают от пола; при выключенном — стоят.
    #[test]
    fn spectrum_analyzer_collects_output_samples() {
        let wav = write_aligned_wav_fixture("mmplayer_player_spectrum.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.set_spectrum_enabled(true);
        assert!(handle.spectrum_enabled());
        handle.play(vec![good_item(1, wav.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_until(|| {
            handle
                .spectrum_bins()
                .iter()
                .any(|db| *db > crate::dsp::spectrum::SPECTRUM_MIN_DB + 1.0)
        });

        // Выключение — флаг снимается (бины могут замереть на последнем значении).
        handle.set_spectrum_enabled(false);
        assert!(!handle.spectrum_enabled());

        handle.shutdown();
        let _ = std::fs::remove_file(&wav);
    }

    #[test]
    fn play_shuffled_sets_shuffle_and_starts_playing() {
        let wav = write_wav_fixture("mmplayer_player_play_shuffled.wav");
        let handle = PlayerHandle::spawn_headless();

        let items: Vec<QueueItem> = (1..=12).map(|id| good_item(id, wav.clone())).collect();
        handle.play_shuffled(items);

        let snap = wait_for_state(&handle, PlaybackState::Playing);
        assert!(snap.shuffle);
        assert_eq!(snap.queue_len, 12);
        assert_eq!(snap.queue_pos, Some(0));

        let qsnap = handle.queue_snapshot();
        assert!(qsnap.shuffle);
        assert_eq!(qsnap.current_index, Some(0));
        assert_eq!(qsnap.track_ids.len(), 12);
        assert_eq!(snap.track_id, Some(qsnap.track_ids[0]));

        let mut sorted = qsnap.track_ids.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (1..=12).collect::<Vec<i64>>());

        handle.shutdown();
        let _ = std::fs::remove_file(&wav);
    }

    // -- (a) переходы snapshot -----------------------------------------------------

    #[test]
    fn snapshot_transitions_playing_paused_stopped() {
        let path = write_wav_fixture("mmplayer_player_transitions.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![good_item(42, path.clone())], 0);
        let playing = wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(playing.track_id, Some(42));
        assert_eq!(playing.queue_len, 1);
        assert_eq!(playing.queue_pos, Some(0));
        assert_eq!(playing.duration_ms, 1000);
        assert_eq!(playing.repeat, RepeatMode::Off);
        assert_eq!(playing.shuffle, false);

        handle.pause();
        let paused = wait_for_state(&handle, PlaybackState::Paused);
        assert_eq!(paused.track_id, Some(42));

        handle.resume();
        wait_for_state(&handle, PlaybackState::Playing);

        handle.stop();
        let stopped = wait_for_state(&handle, PlaybackState::Stopped);
        assert_eq!(stopped.track_id, None);
        assert_eq!(stopped.position_ms, 0);
        assert_eq!(stopped.duration_ms, 0);

        handle.shutdown();
    }

    /// Ручной Next на одиночном треке при repeat=Off — конец очереди → стоп.
    #[test]
    fn next_at_queue_end_stops_playback() {
        let path = write_wav_fixture("mmplayer_player_next_stop.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![good_item(7, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);

        handle.next_track();
        let stopped = wait_for_state(&handle, PlaybackState::Stopped);
        assert_eq!(stopped.track_id, None);

        handle.shutdown();
    }

    // -- (b) epoch-инвалидация -------------------------------------------------------

    #[test]
    fn seek_bumps_epoch_and_updates_position() {
        let path = write_wav_fixture("mmplayer_player_seek.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![good_item(11, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        let epoch_before = handle.epoch_for_tests();

        handle.seek(500);
        wait_until(|| handle.epoch_for_tests() == epoch_before + 1);
        wait_until(|| handle.snapshot().position_ms == 500);

        // Seek за пределами длительности клампится к концу трека.
        handle.seek(999_999);
        wait_until(|| handle.snapshot().position_ms == 1000);

        handle.shutdown();
    }

    #[test]
    fn stale_events_dropped_after_epoch_bump() {
        let handle = PlayerHandle::spawn_headless();

        // Два битых трека в двух разных очередях: каждый порождает TrackError,
        // но событие первой очереди устаревает после bump'а epoch второй.
        // Watermark-модель: после второй очереди watermark = 2 → TrackError
        // epoch 1 дрейнируется ниже watermark, epoch 2 доставляется.
        handle.play(vec![missing_item(1, "first")], 0);
        // spawn_headless уже находится в Stopped — ждать Stopped после первого
        // play() недетерминировано. Синхронизация по epoch (set_queue бампит
        // его всегда): 0 → 1 после первой очереди.
        wait_until(|| handle.epoch_for_tests() == 1);
        wait_for_state(&handle, PlaybackState::Stopped);
        handle.play(vec![missing_item(2, "second")], 0);
        wait_until(|| handle.epoch_for_tests() == 2);
        wait_for_state(&handle, PlaybackState::Stopped);

        // Первое событие (epoch первой очереди) — stale: отброшено.
        let event = handle.take_event().expect("второе событие должно быть доставлено");
        match event {
            PlayerEvent::TrackError { track_id, .. } => assert_eq!(track_id, 2),
            other => panic!("ожидался TrackError, получено: {other:?}"),
        }
        assert!(handle.take_event().is_none(), "очередь событий должна опустеть");

        handle.shutdown();
    }

    // -- watermark-инвалидация take_event (фикс ревью 3.3) -----------------------

    /// (a) Достижимость EOS headless: decode доигрывает до конца при
    /// дрейнующем потребителе, `handle_eos` шлёт `TrackEnded` ДО
    /// `advance_on_eos` (бамп epoch) — и событие при этом доставлено
    /// `take_event`'ом (epoch события не ниже watermark). Регрессия
    /// блокера: фильтр по строгому равенству epoch терял это событие.
    #[test]
    fn track_ended_delivered_on_natural_eos() {
        let path = write_wav_fixture("mmplayer_player_eos_delivery.wav");
        let handle = PlayerHandle::spawn_headless();

        // Headless: cpal-колбэка нет — ring никто не дренирует, decode
        // застынет на полном ring и до EOS не дойдёт. Запускаем потребителя,
        // повторяющего поведение колбэка: gate + pop_slice + короткий sleep.
        let drain_stop = Arc::new(AtomicBool::new(false));
        let drainer = {
            let shared = Arc::clone(&handle.inner.shared);
            let stop = Arc::clone(&drain_stop);
            thread::spawn(move || {
                let mut buffer = [0f32; 2048];
                while !stop.load(Ordering::Acquire) {
                    if !shared.callback_enabled.load(Ordering::Acquire) {
                        thread::sleep(WAIT_STEP);
                        continue;
                    }
                    if shared.ring.pop_slice(&mut buffer) == 0 {
                        thread::sleep(WAIT_STEP);
                    }
                }
            })
        };

        handle.play(vec![good_item(42, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        // Трек (1 с) доигрывает до конца: EOS-переход, очередь из одного
        // элемента исчерпана → стоп. Stopped ставится в finish_queue —
        // ПОСЛЕ send_event, так что событие уже в канале.
        wait_for_state(&handle, PlaybackState::Stopped);

        drain_stop.store(true, Ordering::Release);
        drainer.join().expect("поток-потребитель ring не должен паниковать");

        // Водяной знак не двигался после set_queue (авто-переходы его
        // не бампят): TrackEnded с epoch очереди обязан быть доставлен.
        let watermark = handle.inner.shared.stale_below_epoch.load(Ordering::Acquire);
        let event = handle
            .take_event()
            .expect("TrackEnded после естественного EOS должен быть доставлен");
        match event {
            PlayerEvent::TrackEnded { epoch, track_id, completed, .. } => {
                assert_eq!(track_id, 42);
                assert!(completed, "естественный EOS — completed=true");
                assert!(
                    epoch >= watermark,
                    "epoch события {epoch} должен быть не ниже watermark {watermark}"
                );
            }
            other => panic!("ожидался TrackEnded, получено: {other:?}"),
        }
        assert!(
            handle.take_event().is_none(),
            "после доставки TrackEnded канал событий должен опустеть"
        );

        handle.shutdown();
    }

    /// (b) Seek бампит watermark (note_seek): не забранное из канала
    /// событие авто-skip'а старого epoch дрейнируется и не доставляется.
    #[test]
    fn seek_watermark_discards_pending_events() {
        let path = write_wav_fixture("mmplayer_player_seek_watermark.wav");
        let handle = PlayerHandle::spawn_headless();

        // Очередь [битый, хороший]: авто-skip шлёт TrackError{epoch 1} и
        // переходит к хорошему треку (epoch 2). Watermark после set_queue — 1.
        handle.play(vec![missing_item(1, "seek_wm"), good_item(2, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(handle.snapshot().track_id, Some(2));
        assert_eq!(handle.inner.shared.stale_below_epoch.load(Ordering::Acquire), 1);

        // Seek: note_seek бампит epoch до 3 и watermark до 3 — pending
        // TrackError{epoch 1} становится устаревшим.
        handle.seek(500);
        wait_until(|| handle.snapshot().position_ms == 500);
        assert_eq!(
            handle.inner.shared.stale_below_epoch.load(Ordering::Acquire),
            handle.epoch_for_tests()
        );

        // Событие старого epoch дрейнировано: канал пуст.
        let event = handle.take_event();
        assert!(
            event.is_none(),
            "событие старого epoch после seek должно дрейнироваться, получено: {event:?}"
        );
        // Дрен — насовсем: повторное чтение тоже пусто.
        assert!(handle.take_event().is_none(), "дрен должен удалять событие из канала");

        handle.shutdown();
    }

    /// (c) Новая очередь (set_queue в handle_play) бампит watermark:
    /// не забранное событие первой очереди дрейнируется, вторая очередь
    /// играет с чистым каналом событий.
    #[test]
    fn new_queue_watermark_discards_pending_events() {
        let path = write_wav_fixture("mmplayer_player_queue_watermark.wav");
        let handle = PlayerHandle::spawn_headless();

        // Первая очередь: битый трек → TrackError{epoch 1} → конец очереди.
        handle.play(vec![missing_item(1, "queue_wm_first")], 0);
        wait_until(|| handle.epoch_for_tests() == 1);
        wait_for_state(&handle, PlaybackState::Stopped);

        // Вторая очередь: set_queue бампит epoch до 2 и watermark до 2.
        // Хороший трек без потребителя ring стоит на полном буфере —
        // новых событий не порождает.
        handle.play(vec![good_item(2, path)], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(handle.snapshot().track_id, Some(2));

        // TrackError первой очереди (epoch 1 < watermark 2) дрейнирован.
        let event = handle.take_event();
        assert!(
            event.is_none(),
            "событие первой очереди должно дрейнироваться после set_queue, получено: {event:?}"
        );

        handle.shutdown();
    }

    /// (c) EOS-доставка при преемнике: очередь из двух треков (оба — WAV-фикстуры
    /// кодом), дрейнующий потребитель ring. Оба трека доигрывают до конца —
    /// доставлены ОБА `TrackEnded` (первый `completed:true`), переход по
    /// `advance_on_eos` с бампом epoch; watermark после `set_queue` не двигается —
    /// события с epoch >= watermark доставляются (семантика watermark >=).
    #[test]
    fn eos_delivery_with_successor_delivers_both_track_ended() {
        let first_path = write_wav_fixture("mmplayer_player_eos_succ_first.wav");
        let second_path = write_wav_fixture("mmplayer_player_eos_succ_second.wav");
        let handle = PlayerHandle::spawn_headless();

        // Потребитель ring (повторяет поведение cpal-колбэка): без него decode
        // застынет на полном ring и до EOS не дойдёт.
        let drain_stop = Arc::new(AtomicBool::new(false));
        let drainer = {
            let shared = Arc::clone(&handle.inner.shared);
            let stop = Arc::clone(&drain_stop);
            thread::spawn(move || {
                let mut buffer = [0f32; 2048];
                while !stop.load(Ordering::Acquire) {
                    if !shared.callback_enabled.load(Ordering::Acquire) {
                        thread::sleep(WAIT_STEP);
                        continue;
                    }
                    if shared.ring.pop_slice(&mut buffer) == 0 {
                        thread::sleep(WAIT_STEP);
                    }
                }
            })
        };

        handle.play(vec![good_item(1, first_path), good_item(2, second_path)], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        // Оба трека (по 1 с) доигрывают: EOS-переход к преемнику, затем конец
        // очереди → стоп. Stopped ставится после ОБОИХ send_event.
        wait_for_state(&handle, PlaybackState::Stopped);

        drain_stop.store(true, Ordering::Release);
        drainer.join().expect("поток-потребитель ring не должен паниковать");

        // Переход по advance_on_eos бампит epoch; watermark (set_queue) — нет.
        let watermark = handle.inner.shared.stale_below_epoch.load(Ordering::Acquire);
        let first_event = handle
            .take_event()
            .expect("первый TrackEnded (с преемником) должен быть доставлен");
        let second_event = handle
            .take_event()
            .expect("второй TrackEnded должен быть доставлен");
        match (first_event, second_event) {
            (
                PlayerEvent::TrackEnded { epoch: first_epoch, track_id: first_id, completed: first_completed, .. },
                PlayerEvent::TrackEnded { epoch: second_epoch, track_id: second_id, completed: second_completed, .. },
            ) => {
                assert_eq!(first_id, 1);
                assert!(first_completed, "естественный EOS — completed=true");
                assert_eq!(second_id, 2);
                assert!(second_completed, "второй трек тоже доигран до конца");
                assert_eq!(
                    second_epoch,
                    first_epoch + 1,
                    "переход к преемнику по advance_on_eos бампит epoch"
                );
                assert!(
                    first_epoch >= watermark && second_epoch >= watermark,
                    "оба события должны иметь epoch >= watermark: события {first_epoch}/{second_epoch}, watermark {watermark}"
                );
            }
            other => panic!("ожидались два TrackEnded, получено: {other:?}"),
        }
        assert!(
            handle.take_event().is_none(),
            "после доставки обоих событий канал должен опустеть"
        );

        handle.shutdown();
    }

    /// (b) Ручной Next: ниже порога 30 с — без события; отыграно >= 30 с —
    /// `TrackEnded{completed:false}` (partial-событие для БД) завершаемого трека.
    #[test]
    fn manual_next_sends_partial_track_ended_above_threshold() {
        let first_path = write_wav_fixture("mmplayer_player_next_partial_first.wav");
        let second_path = write_wav_fixture("mmplayer_player_next_partial_second.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![long_item(1, first_path), long_item(2, second_path)], 0);
        wait_for_state(&handle, PlaybackState::Playing);

        // 29 с отыграно — ниже порога: переключение без события.
        handle
            .inner
            .shared
            .played_frames
            .store(29 * u64::from(VIRTUAL_DEVICE_RATE), Ordering::Release);
        handle.next_track();
        wait_until(|| handle.snapshot().track_id == Some(2));
        assert!(
            handle.take_event().is_none(),
            "переключение ниже порога 30 с не должно отправлять событие"
        );

        // 40 с отыграно — partial TrackEnded{completed:false} для трека 2.
        handle
            .inner
            .shared
            .played_frames
            .store(40 * u64::from(VIRTUAL_DEVICE_RATE), Ordering::Release);
        handle.next_track();
        // Конец очереди (repeat=Off) — стоп; событие отправлено до стопа.
        wait_for_state(&handle, PlaybackState::Stopped);

        let event = handle
            .take_event()
            .expect("переключение с played_ms >= 30 с должно отправлять TrackEnded");
        match event {
            PlayerEvent::TrackEnded { track_id, played_ms, completed, .. } => {
                assert_eq!(track_id, 2, "событие относится к завершаемому треку");
                assert_eq!(played_ms, 40_000, "позиция на момент переключения");
                assert!(!completed, "ручное переключение — partial-событие");
            }
            other => panic!("ожидался TrackEnded, получено: {other:?}"),
        }
        assert!(handle.take_event().is_none(), "канал событий должен опустеть");

        handle.shutdown();
    }

    /// (b) Ручной Prev с позицией > 3000 мс: рестарт текущего трека — это
    /// завершившееся прослушивание, поэтому тоже шлётся partial TrackEnded
    /// (порог 30 с), а воспроизведение продолжается тем же треком.
    #[test]
    fn manual_prev_above_threshold_sends_partial_and_restarts() {
        let first_path = write_wav_fixture("mmplayer_player_prev_partial_first.wav");
        let second_path = write_wav_fixture("mmplayer_player_prev_partial_second.wav");
        let handle = PlayerHandle::spawn_headless();

        // Старт со второго трека: prev при позиции > 3000 мс рестартует текущий.
        handle.play(vec![long_item(1, first_path), long_item(2, second_path)], 1);
        wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(handle.snapshot().track_id, Some(2));

        handle
            .inner
            .shared
            .played_frames
            .store(35 * u64::from(VIRTUAL_DEVICE_RATE), Ordering::Release);
        handle.prev_track();

        let event = wait_for_event(&handle);
        match event {
            PlayerEvent::TrackEnded { track_id, played_ms, completed, .. } => {
                assert_eq!(track_id, 2, "событие относится к завершаемому прослушиванию");
                assert_eq!(played_ms, 35_000);
                assert!(!completed, "ручное переключение — partial-событие");
            }
            other => panic!("ожидался TrackEnded, получено: {other:?}"),
        }

        // Рестарт того же трека: epoch бампнут (новое прослушивание), играет.
        wait_until(|| handle.epoch_for_tests() >= 2);
        assert_eq!(handle.snapshot().state, PlaybackState::Playing);
        assert_eq!(handle.snapshot().track_id, Some(2));

        handle.shutdown();
    }
    // -- serde-контракты -----------------------------------------------------------

    #[test]
    fn snapshot_serializes_camel_case_fields() {
        let snapshot = PlayerSnapshot {
            state: PlaybackState::Playing,
            track_id: Some(7),
            position_ms: 1500,
            duration_ms: 3000,
            volume: 0.5,
            shuffle: true,
            repeat: RepeatMode::All,
            queue_len: 10,
            queue_pos: Some(3),
        };
        let json = serde_json::to_string(&snapshot).expect("snapshot должен сериализоваться");
        assert!(json.contains("\"state\":\"playing\""), "json: {json}");
        assert!(json.contains("\"trackId\":7"), "json: {json}");
        assert!(json.contains("\"positionMs\":1500"), "json: {json}");
        assert!(json.contains("\"durationMs\":3000"), "json: {json}");
        assert!(json.contains("\"volume\":0.5"), "json: {json}");
        assert!(json.contains("\"shuffle\":true"), "json: {json}");
        assert!(json.contains("\"repeat\":\"all\""), "json: {json}");
        assert!(json.contains("\"queueLen\":10"), "json: {json}");
        assert!(json.contains("\"queuePos\":3"), "json: {json}");
    }

    #[test]
    fn playback_state_serializes_lowercase() {
        assert_eq!(
            serde_json::to_string(&PlaybackState::Playing).expect("должно сериализоваться"),
            "\"playing\""
        );
        assert_eq!(
            serde_json::to_string(&PlaybackState::Paused).expect("должно сериализоваться"),
            "\"paused\""
        );
        assert_eq!(
            serde_json::to_string(&PlaybackState::Stopped).expect("должно сериализоваться"),
            "\"stopped\""
        );
    }

    // -- нормализация громкости ------------------------------------------------------

    #[test]
    fn volume_is_normalized_to_unit_range() {
        assert_eq!(normalize_volume(0.25), 0.25);
        assert_eq!(normalize_volume(-1.0), 0.0);
        assert_eq!(normalize_volume(2.0), 1.0);
        assert_eq!(normalize_volume(f32::NAN), 0.0);
        assert_eq!(normalize_volume(f32::INFINITY), 0.0);
    }

    // -- предзагрузка следующего трека ----------------------------------------

    #[test]
    fn preload_accelerates_manual_next_and_chains_third_track() {
        let path1 = write_wav_fixture("mmplayer_preload_next_1.wav");
        let path2 = write_wav_fixture("mmplayer_preload_next_2.wav");
        let path3 = write_wav_fixture("mmplayer_preload_next_3.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(
            vec![
                good_item(1, path1),
                good_item(2, path2),
                good_item(3, path3),
            ],
            0,
        );
        wait_for_state(&handle, PlaybackState::Playing);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(2));

        handle.next_track();
        wait_until(|| handle.snapshot().track_id == Some(2));
        assert_eq!(handle.preload_hits_for_tests(), 1);
        assert!(!handle.inner.shared.ring.is_empty(), "предбуфер должен сразу наполнить ring");

        // После перехода на трек 2 автоматически предзагружается трек 3.
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(3));

        handle.shutdown();
    }

    #[test]
    fn preload_handles_gapless_eos_transition() {
        let path1 = write_wav_fixture("mmplayer_preload_eos_1.wav");
        let path2 = write_wav_fixture("mmplayer_preload_eos_2.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![good_item(10, path1), good_item(20, path2)], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(20));

        // Осушаем ring до естественного EOS трека 10.
        let mut sink = [0.0f32; 4096];
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while handle.snapshot().track_id == Some(10) {
            assert!(Instant::now() < deadline, "автопереход на трек 20 не произошёл");
            let popped = handle.inner.shared.ring.pop_slice(&mut sink);
            if popped == 0 {
                thread::sleep(WAIT_STEP);
            }
        }

        assert_eq!(handle.snapshot().track_id, Some(20));
        assert_eq!(handle.preload_hits_for_tests(), 1);
        let first_event = wait_for_event(&handle);
        assert!(
            matches!(first_event, PlayerEvent::TrackEnded { track_id: 10, completed: true, .. }),
            "ожидался TrackEnded(10, completed=true), получено: {first_event:?}"
        );

        // Доигрываем предзагруженный трек 20 до конца и проверяем корректный EOS → Stopped.
        let deadline2 = Instant::now() + WAIT_TIMEOUT;
        while handle.snapshot().state != PlaybackState::Stopped {
            assert!(Instant::now() < deadline2, "трек 20 не доиграл до Stopped");
            let popped = handle.inner.shared.ring.pop_slice(&mut sink);
            if popped == 0 {
                thread::sleep(WAIT_STEP);
            }
        }
        let second_event = wait_for_event(&handle);
        assert!(
            matches!(second_event, PlayerEvent::TrackEnded { track_id: 20, completed: true, .. }),
            "ожидался TrackEnded(20, completed=true), получено: {second_event:?}"
        );

        handle.shutdown();
    }

    #[test]
    fn preload_invalidates_on_enqueue_next_remove_and_repeat_change() {
        let path1 = write_wav_fixture("mmplayer_preload_inv_1.wav");
        let path2 = write_wav_fixture("mmplayer_preload_inv_2.wav");
        let path99 = write_wav_fixture("mmplayer_preload_inv_99.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![good_item(1, path1), good_item(2, path2)], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(2));

        // Вставка «Воспроизвести следующим» переключает цель предзагрузки на 99.
        handle.enqueue_next(vec![good_item(99, path99)]);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(99));

        // Удаление вставленного трека возвращает цель предзагрузки к 2.
        handle.remove_at(1);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(2));

        // RepeatMode::One предзагружает повтор текущего трека (1).
        handle.set_repeat(RepeatMode::One);
        wait_until(|| handle.preloaded_track_id_for_tests() == Some(1));

        // Stop инвалидирует предзагрузку.
        handle.stop();
        wait_for_state(&handle, PlaybackState::Stopped);
        assert_eq!(handle.preloaded_track_id_for_tests(), None);

        handle.shutdown();
    }

    #[test]
    fn preload_broken_next_track_does_not_interrupt_current_and_skips_on_next() {
        let path1 = write_wav_fixture("mmplayer_preload_broken_1.wav");
        let path3 = write_wav_fixture("mmplayer_preload_broken_3.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(
            vec![
                good_item(1, path1),
                missing_item(2, "preload_broken"),
                good_item(3, path3),
            ],
            0,
        );
        wait_for_state(&handle, PlaybackState::Playing);

        // Даём предзагрузчику время споткнуться о битый трек 2 — текущий трек не прерывается
        // и никаких ошибок заранее не эмитится.
        thread::sleep(Duration::from_millis(60));
        assert_eq!(handle.snapshot().state, PlaybackState::Playing);
        assert_eq!(handle.snapshot().track_id, Some(1));
        assert_eq!(handle.take_event(), None);

        // При реальном переходе битый трек 2 выдаёт TrackError и пропускается до 3.
        handle.next_track();
        wait_until(|| handle.snapshot().track_id == Some(3));
        let err_event = wait_for_event(&handle);
        assert!(
            matches!(err_event, PlayerEvent::TrackError { track_id: 2, .. }),
            "ожидался TrackError для битого трека 2, получено: {err_event:?}"
        );

        handle.shutdown();
    }

    #[test]
    fn dsp_state_updates_lock_free_via_handle() {
        let handle = PlayerHandle::spawn_headless();
        assert!(handle.dsp_state().bypass);
        assert_eq!(handle.dsp_state().bands.len(), 10);

        let applied = handle.set_dsp_state(DspState {
            bypass: false,
            crossfade_sec: 4.0,
            preamp_db: 2.5,
            bands: vec![6.0, 3.0, 0.0, -2.0, 0.0, 1.5, 0.0, 0.0, 4.0, 15.0],
            eq_mode: EqMode::Graphic,
            replay_gain_mode: ReplayGainMode::Off,
            parametric_bands: vec![],
        });
        assert!(!applied.bypass);
        assert_eq!(applied.preamp_db, 2.5);
        assert_eq!(applied.bands[9], 12.0);
        assert_eq!(handle.dsp_state(), applied);

        handle.shutdown();
    }

    #[test]
    fn crossfade_overlaps_two_tracks_and_delivers_both_track_ended() {
        let first_path = write_wav_fixture("mmplayer_crossfade_first.wav");
        let second_path = write_wav_fixture("mmplayer_crossfade_second.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.set_dsp_state(DspState {
            bypass: true,
            crossfade_sec: 0.5,
            preamp_db: 0.0,
            bands: vec![0.0; 10],
            eq_mode: EqMode::Graphic,
            replay_gain_mode: ReplayGainMode::Off,
            parametric_bands: vec![],
        });

        let drain_stop = Arc::new(AtomicBool::new(false));
        let drained_samples = Arc::new(AtomicU64::new(0));
        let drainer = {
            let shared = Arc::clone(&handle.inner.shared);
            let stop = Arc::clone(&drain_stop);
            let counter = Arc::clone(&drained_samples);
            thread::spawn(move || {
                let mut buffer = [0f32; 2048];
                while !stop.load(Ordering::Acquire) {
                    if !shared.callback_enabled.load(Ordering::Acquire) {
                        thread::sleep(WAIT_STEP);
                        continue;
                    }
                    let got = shared.ring.pop_slice(&mut buffer);
                    if got == 0 {
                        thread::sleep(WAIT_STEP);
                    } else {
                        counter.fetch_add(got as u64, Ordering::Relaxed);
                    }
                }
            })
        };

        handle.play(vec![good_item(1, first_path), good_item(2, second_path)], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_for_state(&handle, PlaybackState::Stopped);

        drain_stop.store(true, Ordering::Release);
        let _ = drainer.join();

        let first = wait_for_event(&handle);
        let second = wait_for_event(&handle);
        assert!(
            matches!(first, PlayerEvent::TrackEnded { track_id: 1, completed: true, .. }),
            "ожидался TrackEnded для трека 1, получено: {first:?}"
        );
        assert!(
            matches!(second, PlayerEvent::TrackEnded { track_id: 2, completed: true, .. }),
            "ожидался TrackEnded для трека 2, получено: {second:?}"
        );

        // 2 трека по 1 с = 192_000 сэмплов без кроссфейда; при 0.5 с наложения ~144_000 сэмплов.
        let total = drained_samples.load(Ordering::Relaxed);
        assert!(
            total < 170_000 && total > 110_000,
            "ожидалось наложение ~0.5 с (~144_000 сэмплов), получено: {total}"
        );

        handle.shutdown();
    }

    /// Регрессия бага завершения сингла/альбома: после естественного EOS
    /// (очередь перешла в `Stopped`, декодер закрыт) повторный `resume()`
    /// обязан заново запустить текущий трек, а не оставаться в `Stopped`.
    #[test]
    fn resume_after_natural_eos_restarts_finished_track() {
        let path = write_wav_fixture("mmplayer_eos_resume.wav");
        let handle = PlayerHandle::spawn_headless();

        let drain_stop = Arc::new(AtomicBool::new(false));
        let drainer = {
            let shared = Arc::clone(&handle.inner.shared);
            let stop = Arc::clone(&drain_stop);
            thread::spawn(move || {
                let mut buffer = [0f32; 2048];
                while !stop.load(Ordering::Acquire) {
                    if !shared.callback_enabled.load(Ordering::Acquire) {
                        thread::sleep(WAIT_STEP);
                        continue;
                    }
                    if shared.ring.pop_slice(&mut buffer) == 0 {
                        thread::sleep(WAIT_STEP);
                    }
                }
            })
        };

        handle.play(vec![good_item(77, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_for_state(&handle, PlaybackState::Stopped);

        drain_stop.store(true, Ordering::Release);
        drainer.join().expect("drainer не должен паниковать");

        // Забираем TrackEnded первого прослушивания.
        assert!(matches!(
            handle.take_event(),
            Some(PlayerEvent::TrackEnded { track_id: 77, completed: true, .. })
        ));

        // Нажатие Play после окончания сингла перезапускает трек с начала.
        handle.resume();
        let resumed = wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(resumed.track_id, Some(77));
        assert_eq!(resumed.queue_pos, Some(0));
        assert_eq!(resumed.duration_ms, 1000);

        handle.shutdown();
        let _ = std::fs::remove_file(&path);
    }

    /// Регрессия бага завершения сингла/альбома: после естественного EOS
    /// перемотка `seek()` открывает трек на паузе в выбранной позиции (не теряя
    /// событие `TrackEnded` прошлого прослушивания), а затем `resume()` запускает
    /// воспроизведение с этой позиции.
    #[test]
    fn seek_then_resume_after_natural_eos_reopens_track_and_preserves_eos_event() {
        let path = write_wav_fixture("mmplayer_eos_seek_resume.wav");
        let handle = PlayerHandle::spawn_headless();

        let drain_stop = Arc::new(AtomicBool::new(false));
        let drainer = {
            let shared = Arc::clone(&handle.inner.shared);
            let stop = Arc::clone(&drain_stop);
            thread::spawn(move || {
                let mut buffer = [0f32; 2048];
                while !stop.load(Ordering::Acquire) {
                    if !shared.callback_enabled.load(Ordering::Acquire) {
                        thread::sleep(WAIT_STEP);
                        continue;
                    }
                    if shared.ring.pop_slice(&mut buffer) == 0 {
                        thread::sleep(WAIT_STEP);
                    }
                }
            })
        };

        handle.play(vec![good_item(88, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        wait_for_state(&handle, PlaybackState::Stopped);

        drain_stop.store(true, Ordering::Release);
        drainer.join().expect("drainer не должен паниковать");

        // Не забирая TrackEnded, сразу делаем seek в середину трека.
        handle.seek(450);
        let paused = wait_for_state(&handle, PlaybackState::Paused);
        assert_eq!(paused.track_id, Some(88));
        assert_eq!(paused.position_ms, 450);

        // TrackEnded прошлого прослушивания НЕ должен быть отброшен watermark'ом.
        assert!(matches!(
            handle.take_event(),
            Some(PlayerEvent::TrackEnded { track_id: 88, completed: true, .. })
        ));

        // Теперь Play продолжает с выбранной позиции.
        handle.resume();
        let playing = wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(playing.track_id, Some(88));
        assert!(playing.position_ms >= 400);

        handle.shutdown();
        let _ = std::fs::remove_file(&path);
    }

    /// После остановки сингла на позиции > 3 с нажатие Prev перезапускает трек.
    #[test]
    fn prev_after_finished_single_restarts_track() {
        let path = write_wav_fixture("mmplayer_eos_prev.wav");
        let handle = PlayerHandle::spawn_headless();

        handle.play(vec![long_item(91, path.clone())], 0);
        wait_for_state(&handle, PlaybackState::Playing);
        // Эмулируем окончание трека после 60 с и переход в Stopped через finish_queue.
        handle.stop();
        wait_for_state(&handle, PlaybackState::Stopped);
        handle
            .inner
            .shared
            .snap
            .write()
            .unwrap()
            .position_ms = 60_000;

        handle.prev_track();
        let playing = wait_for_state(&handle, PlaybackState::Playing);
        assert_eq!(playing.track_id, Some(91));
        assert_eq!(playing.position_ms, 0);

        handle.shutdown();
        let _ = std::fs::remove_file(&path);
    }

    /// Подряд идущие команды Seek сворачиваются в последнюю, а следующая
    /// не-Seek команда сохраняется для немедленной обработки без потерь.
    #[test]
    fn coalesce_seek_keeps_latest_target_and_preserves_trailing_command() {
        let (tx, rx) = mpsc::sync_channel::<PlayerCommand>(8);
        tx.send(PlayerCommand::Seek { position_ms: 20_000 }).unwrap();
        tx.send(PlayerCommand::Seek { position_ms: 45_000 }).unwrap();
        tx.send(PlayerCommand::Seek { position_ms: 84_000 }).unwrap();
        tx.send(PlayerCommand::Pause).unwrap();
        tx.send(PlayerCommand::Seek { position_ms: 90_000 }).unwrap();

        let (coalesced, pending) =
            coalesce_seek_command(PlayerCommand::Seek { position_ms: 10_000 }, &rx);
        assert!(matches!(coalesced, PlayerCommand::Seek { position_ms: 84_000 }));
        assert!(matches!(pending, Some(PlayerCommand::Pause)));
        // Команда после Pause осталась в канале и не была потеряна.
        assert!(matches!(rx.try_recv(), Ok(PlayerCommand::Seek { position_ms: 90_000 })));
    }
}

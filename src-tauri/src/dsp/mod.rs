//! DSP-пайплайн MMPlayer: 10-полосный графический эквалайзер (Biquad IIR) + Preamp + честный Bypass.
//!
//! ## Архитектура и real-time гарантии
//! * [`DspPipeline`] — потокобезопасное хранилище параметров на базе атомиков
//!   (обновляется из UI/Tauri-команд, читается в cpal-колбэке без блокировок и аллокаций).
//! * [`DspProcessor`] — владеет коэффициентами и внутренними состояниями фильтров
//!   (`z1`, `z2` в `f64` для точности на низких частотах 32–64 Гц), живёт внутри
//!   аудио-колбэка и пересчитывает коэффициенты только при изменении `generation`.
//! * В режиме `Bypass` (`bypass = true`) [`DspProcessor::process_in_place`] не трогает
//!   входной буфер — сигнал проходит байт-в-байт без изменений.

use std::f64::consts::{PI, SQRT_2};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Количество полос стандартного 10-полосного графического эквалайзера (ISO 1-octave).
pub const EQ_BAND_COUNT: usize = 10;

/// Центральные частоты полос эквалайзера, Гц.
pub const EQ_BAND_FREQUENCIES: [f64; EQ_BAND_COUNT] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Нижняя граница усиления полосы и предусиления, дБ.
pub const EQ_MIN_GAIN_DB: f32 = -12.0;

/// Верхняя граница усиления полосы и предусиления, дБ.
pub const EQ_MAX_GAIN_DB: f32 = 12.0;

/// Максимальная длительность плавного перехода (Crossfade), сек.
pub const MAX_CROSSFADE_SEC: f32 = 12.0;

/// Минимальная эффективная длительность кроссфейда, мс (короче — обычный бесшовный переход).
pub const MIN_CROSSFADE_MS: u64 = 50;

/// Добротность Q для октавного 10-полосного Peaking EQ (`sqrt(2)` — стандартное
/// пересечение соседних полос на -3 дБ без провалов и горбов).
const EQ_PEAKING_Q: f64 = SQRT_2;

/// Порог усиления (дБ), ниже которого полоса считается плоской и пропускается.
const GAIN_EPSILON_DB: f64 = 1e-4;

/// Порог защиты от denormal-чисел в состояниях IIR-фильтров (исключает просадки CPU на тишине).
const DENORMAL_THRESHOLD: f64 = 1e-25;

/// Длительность сглаживания (рампа) предусиления при изменении, мс.
const PREAMP_RAMP_MS: f64 = 10.0;

/// Количество аудиоканалов (стерео interleaved: L, R, L, R...).
const STEREO_CHANNELS: usize = 2;

/// Сериализуемое состояние DSP-пайплайна (serde-контракт — camelCase, совпадает с UI `DspState`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspState {
    /// Режим полного обхода DSP (честный тракт без обработки).
    pub bypass: bool,
    /// Длительность плавного перехода между треками, сек (0..=12).
    pub crossfade_sec: f32,
    /// Предусиление, дБ (-12..=12).
    pub preamp_db: f32,
    /// Усиление по 10 полосам эквалайзера, дБ (-12..=12).
    pub bands: Vec<f32>,
}

impl Default for DspState {
    fn default() -> Self {
        Self {
            bypass: true,
            crossfade_sec: 2.0,
            preamp_db: 0.0,
            bands: vec![0.0; EQ_BAND_COUNT],
        }
    }
}

impl DspState {
    /// Приводит входные параметры к допустимым границам и ровно 10 полосам.
    /// Нечисловые (`NaN`/`Inf`) значения заменяются на `0.0`.
    pub fn normalized(self) -> Self {
        let preamp_db = normalize_gain_db(self.preamp_db);
        let crossfade_sec = normalize_crossfade_sec(self.crossfade_sec);
        let mut bands = Vec::with_capacity(EQ_BAND_COUNT);
        for idx in 0..EQ_BAND_COUNT {
            let raw = self.bands.get(idx).copied().unwrap_or(0.0);
            bands.push(normalize_gain_db(raw));
        }
        Self {
            bypass: self.bypass,
            crossfade_sec,
            preamp_db,
            bands,
        }
    }
}

fn normalize_gain_db(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
    } else {
        0.0
    }
}

fn normalize_crossfade_sec(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, MAX_CROSSFADE_SEC)
    } else {
        0.0
    }
}

/// Перевод усиления из децибел в линейный коэффициент: `10^(db / 20)`.
#[inline]
pub fn db_to_linear(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

/// Нормализованные коэффициенты Biquad-фильтра (Direct Form II Transposed).
#[derive(Debug, Clone, Copy, PartialEq)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    active: bool,
}

impl BiquadCoeffs {
    const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            active: false,
        }
    }

    /// Вычисляет коэффициенты Peaking EQ по Audio EQ Cookbook (Robert Bristow-Johnson).
    /// При нулевом усилении или частоте вблизи/выше Найквиста возвращает единичный фильтр.
    fn peaking(sample_rate: f64, freq_hz: f64, q: f64, gain_db: f64) -> Self {
        if !sample_rate.is_finite()
            || !freq_hz.is_finite()
            || !q.is_finite()
            || !gain_db.is_finite()
            || sample_rate <= 0.0
            || freq_hz <= 0.0
            || q <= 0.0
            || freq_hz >= sample_rate * 0.49
            || gain_db.abs() < GAIN_EPSILON_DB
        {
            return Self::identity();
        }

        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega0 = 2.0 * PI * freq_hz / sample_rate;
        let cos_w0 = omega0.cos();
        let sin_w0 = omega0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        let inv_a0 = 1.0 / a0;
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
            active: true,
        }
    }
}

/// Внутреннее состояние Biquad-фильтра для одного канала (Direct Form II Transposed).
#[derive(Debug, Default, Clone, Copy)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f64, c: &BiquadCoeffs) -> f64 {
        let y = c.b0 * x + self.z1;
        let mut z1 = c.b1 * x - c.a1 * y + self.z2;
        let mut z2 = c.b2 * x - c.a2 * y;

        // Подавление denormal-значений на тишине и защита от NaN/Inf.
        if !z1.is_finite() || z1.abs() < DENORMAL_THRESHOLD {
            z1 = 0.0;
        }
        if !z2.is_finite() || z2.abs() < DENORMAL_THRESHOLD {
            z2 = 0.0;
        }
        self.z1 = z1;
        self.z2 = z2;

        if y.is_finite() { y } else { 0.0 }
    }
}

/// Потокобезопасное lock-free хранилище параметров DSP-пайплайна.
///
/// Живёт в `Shared` плеера: UI-команды обновляют атомики и инкрементируют `generation`,
/// а [`DspProcessor`] внутри аудио-колбэка подхватывает изменения без блокировок.
#[derive(Debug)]
pub struct DspPipeline {
    bypass: AtomicBool,
    crossfade_sec: AtomicU32,
    preamp_db: AtomicU32,
    bands: [AtomicU32; EQ_BAND_COUNT],
    generation: AtomicU64,
    reset_counter: AtomicU64,
}

impl Default for DspPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl DspPipeline {
    /// Создаёт пайплайн в режиме Bypass со всеми полосами в `0.0 дБ`.
    pub fn new() -> Self {
        let initial = DspState::default();
        Self {
            bypass: AtomicBool::new(initial.bypass),
            crossfade_sec: AtomicU32::new(initial.crossfade_sec.to_bits()),
            preamp_db: AtomicU32::new(initial.preamp_db.to_bits()),
            bands: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            generation: AtomicU64::new(1),
            reset_counter: AtomicU64::new(0),
        }
    }

    /// Применяет новое состояние DSP (значения нормализуются). Возвращает нормализованное состояние.
    pub fn apply_state(&self, state: DspState) -> DspState {
        let norm = state.normalized();
        self.bypass.store(norm.bypass, Ordering::Relaxed);
        self.crossfade_sec
            .store(norm.crossfade_sec.to_bits(), Ordering::Relaxed);
        self.preamp_db
            .store(norm.preamp_db.to_bits(), Ordering::Relaxed);
        for (slot, &gain) in self.bands.iter().zip(norm.bands.iter()) {
            slot.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.generation.fetch_add(1, Ordering::Release);
        norm
    }

    /// Возвращает снимок текущего состояния DSP.
    pub fn state(&self) -> DspState {
        let _ = self.generation.load(Ordering::Acquire);
        let bypass = self.bypass.load(Ordering::Relaxed);
        let crossfade_sec = f32::from_bits(self.crossfade_sec.load(Ordering::Relaxed));
        let preamp_db = f32::from_bits(self.preamp_db.load(Ordering::Relaxed));
        let bands = self
            .bands
            .iter()
            .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)))
            .collect();
        DspState {
            bypass,
            crossfade_sec,
            preamp_db,
            bands,
        }
    }

    /// Сигнализирует аудио-процессору сбросить состояния IIR-фильтров
    /// (вызывается на seek, смене трека или stop, чтобы исключить перенос хвоста).
    pub fn request_reset(&self) {
        self.reset_counter.fetch_add(1, Ordering::Release);
    }

    /// Текущая длительность плавного перехода (Crossfade), сек (`0.0..=12.0`).
    pub fn crossfade_sec(&self) -> f32 {
        f32::from_bits(self.crossfade_sec.load(Ordering::Relaxed))
    }

    /// Создаёт real-time процессор для указанной частоты дискретизации устройства.
    pub fn create_processor(&self, sample_rate: u32) -> DspProcessor {
        let mut processor = DspProcessor::new(sample_rate);
        processor.sync_from_pipeline(self);
        processor
    }
}

/// Real-time процессор 10-полосного эквалайзера.
///
/// Владеет коэффициентами и буферами задержки `z1/z2` для 2 каналов (стерео).
/// Вызывается исключительно из аудио-колбэка (без аллокаций и блокировок).
#[derive(Debug, Clone)]
pub struct DspProcessor {
    sample_rate: f64,
    bypass: bool,
    was_active: bool,
    preamp_current: f64,
    preamp_target: f64,
    preamp_step: f64,
    coeffs: [BiquadCoeffs; EQ_BAND_COUNT],
    states: [[BiquadState; STEREO_CHANNELS]; EQ_BAND_COUNT],
    applied_generation: u64,
    applied_reset: u64,
}

impl DspProcessor {
    /// Создаёт процессор для заданной частоты дискретизации.
    pub fn new(sample_rate: u32) -> Self {
        let sr = f64::from(sample_rate);
        let ramp_frames = if sr > 0.0 {
            (sr * PREAMP_RAMP_MS / 1000.0).max(1.0)
        } else {
            1.0
        };
        Self {
            sample_rate: sr,
            bypass: true,
            was_active: false,
            preamp_current: 1.0,
            preamp_target: 1.0,
            preamp_step: 4.0 / ramp_frames,
            coeffs: [BiquadCoeffs::identity(); EQ_BAND_COUNT],
            states: [[BiquadState::default(); STEREO_CHANNELS]; EQ_BAND_COUNT],
            applied_generation: 0,
            applied_reset: 0,
        }
    }

    /// Обнуляет внутренние состояния всех Biquad-фильтров.
    pub fn reset_states(&mut self) {
        for band in &mut self.states {
            for ch in band {
                ch.reset();
            }
        }
    }

    /// Подхватывает обновлённые параметры и запросы сброса из [`DspPipeline`] без блокировок.
    fn sync_from_pipeline(&mut self, pipeline: &DspPipeline) {
        let reset = pipeline.reset_counter.load(Ordering::Acquire);
        if reset != self.applied_reset {
            self.reset_states();
            self.applied_reset = reset;
        }

        let generation = pipeline.generation.load(Ordering::Acquire);
        if generation == self.applied_generation {
            return;
        }

        self.bypass = pipeline.bypass.load(Ordering::Relaxed);
        let preamp_db = f64::from(f32::from_bits(pipeline.preamp_db.load(Ordering::Relaxed)));
        self.preamp_target = db_to_linear(preamp_db);

        for idx in 0..EQ_BAND_COUNT {
            let gain_db = f64::from(f32::from_bits(pipeline.bands[idx].load(Ordering::Relaxed)));
            self.coeffs[idx] = BiquadCoeffs::peaking(
                self.sample_rate,
                EQ_BAND_FREQUENCIES[idx],
                EQ_PEAKING_Q,
                gain_db,
            );
        }

        // Если это первая синхронизация, ставим preamp сразу в целевое значение.
        if self.applied_generation == 0 {
            self.preamp_current = self.preamp_target;
        }
        self.applied_generation = generation;
    }

    /// Обрабатывает interleaved stereo буфер `f32` на месте.
    ///
    /// В режиме `Bypass` буфер не изменяется байт-в-байт.
    pub fn process_in_place(&mut self, buffer: &mut [f32], pipeline: &DspPipeline) {
        self.sync_from_pipeline(pipeline);

        if self.bypass {
            if self.was_active {
                self.reset_states();
                self.preamp_current = self.preamp_target;
                self.was_active = false;
            }
            return;
        }

        self.was_active = true;

        let preamp_step = self.preamp_step;
        let preamp_target = self.preamp_target;

        for frame in buffer.chunks_exact_mut(STEREO_CHANNELS) {
            // Плавный переход предусиления для исключения щелчков.
            if (self.preamp_current - preamp_target).abs() <= preamp_step {
                self.preamp_current = preamp_target;
            } else if self.preamp_current < preamp_target {
                self.preamp_current += preamp_step;
            } else {
                self.preamp_current -= preamp_step;
            }

            let mut left = f64::from(frame[0]) * self.preamp_current;
            let mut right = f64::from(frame[1]) * self.preamp_current;

            for band_idx in 0..EQ_BAND_COUNT {
                let c = &self.coeffs[band_idx];
                if !c.active {
                    continue;
                }
                left = self.states[band_idx][0].process(left, c);
                right = self.states[band_idx][1].process(right, c);
            }

            frame[0] = left as f32;
            frame[1] = right as f32;
        }
    }
}

/// Коэффициенты equal-power кроссфейда `(fade_out, fade_in)` для прогресса `t` в `[0.0, 1.0]`.
///
/// Используется кривая `cos(t * pi/2)` / `sin(t * pi/2)`, сохраняющая постоянную
/// воспринимаемую громкость (`cos^2 + sin^2 = 1`) без провала в середине перехода.
#[inline]
pub fn equal_power_gains(progress: f64) -> (f32, f32) {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let angle = t * (PI * 0.5);
    (angle.cos() as f32, angle.sin() as f32)
}

/// Вычисляет эффективную длину кроссфейда в стерео-кадрах.
///
/// Ограничивается половиной длительности текущего трека (чтобы кроссфейд не перекрывал
/// весь трек). Если `crossfade_sec <= 0`, частота невалидна или итоговая длина меньше
/// [`MIN_CROSSFADE_MS`], возвращает `0` (кроссфейд не применяется).
pub fn compute_crossfade_frames(crossfade_sec: f32, track_duration_ms: i64, sample_rate: u32) -> u64 {
    if !crossfade_sec.is_finite()
        || crossfade_sec <= 0.0
        || track_duration_ms <= 0
        || sample_rate == 0
    {
        return 0;
    }
    let total_track_frames = (track_duration_ms as u64)
        .saturating_mul(u64::from(sample_rate))
        / 1000;
    let max_frames = total_track_frames / 2;
    let requested_frames =
        (f64::from(crossfade_sec.clamp(0.0, MAX_CROSSFADE_SEC)) * f64::from(sample_rate)).round()
            as u64;
    let effective = requested_frames.min(max_frames);
    let min_frames = MIN_CROSSFADE_MS.saturating_mul(u64::from(sample_rate)) / 1000;
    if effective < min_frames {
        0
    } else {
        effective
    }
}

/// Микширует `frames` стерео-кадров уходящего (`outgoing`) и входящего (`incoming`) буферов
/// в `output` по equal-power кривой, начиная с позиции `start_frame` из `total_frames`.
/// Возвращает новое значение счётчика кадров кроссфейда.
pub fn mix_crossfade_stereo(
    outgoing: &[f32],
    incoming: &[f32],
    output: &mut Vec<f32>,
    start_frame: u64,
    total_frames: u64,
    frames: usize,
) -> u64 {
    if frames == 0 || total_frames == 0 {
        return start_frame;
    }
    let denom = total_frames as f64;
    output.reserve(frames * STEREO_CHANNELS);
    for idx in 0..frames {
        let frame_pos = start_frame.saturating_add(idx as u64);
        let progress = (frame_pos as f64) / denom;
        let (out_gain, in_gain) = equal_power_gains(progress);
        let sample_idx = idx * STEREO_CHANNELS;

        let out_l = outgoing.get(sample_idx).copied().unwrap_or(0.0);
        let out_r = outgoing.get(sample_idx + 1).copied().unwrap_or(0.0);
        let in_l = incoming.get(sample_idx).copied().unwrap_or(0.0);
        let in_r = incoming.get(sample_idx + 1).copied().unwrap_or(0.0);

        output.push(out_l * out_gain + in_l * in_gain);
        output.push(out_r * out_gain + in_r * in_gain);
    }
    start_frame.saturating_add(frames as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SR: u32 = 48_000;

    /// Генерирует стерео синусоиду заданной частоты и измеряет RMS во второй половине
    /// (после установления переходного процесса фильтра).
    fn measure_gain_db(pipeline: &DspPipeline, freq_hz: f64, sample_rate: u32) -> f64 {
        let mut processor = pipeline.create_processor(sample_rate);
        let total_frames = (sample_rate as usize) / 2; // 0.5 сек
        let settle_frames = total_frames / 2;
        let mut buffer = vec![0.0_f32; total_frames * STEREO_CHANNELS];

        let amplitude = 0.25_f64;
        for frame in 0..total_frames {
            let t = (frame as f64) / f64::from(sample_rate);
            let s = (2.0 * PI * freq_hz * t).sin() * amplitude;
            buffer[frame * 2] = s as f32;
            buffer[frame * 2 + 1] = s as f32;
        }

        let input_rms = {
            let mut sum_sq = 0.0_f64;
            for frame in settle_frames..total_frames {
                let s = f64::from(buffer[frame * 2]);
                sum_sq += s * s;
            }
            (sum_sq / ((total_frames - settle_frames) as f64)).sqrt()
        };

        processor.process_in_place(&mut buffer, pipeline);

        let output_rms = {
            let mut sum_sq = 0.0_f64;
            for frame in settle_frames..total_frames {
                let s = f64::from(buffer[frame * 2]);
                sum_sq += s * s;
            }
            (sum_sq / ((total_frames - settle_frames) as f64)).sqrt()
        };

        20.0 * (output_rms / input_rms).log10()
    }

    /// Bypass не изменяет сигнал: буфер на выходе байт-в-байт идентичен входу,
    /// даже если полосы и preamp ненулевые.
    #[test]
    fn bypass_is_identity() {
        let pipeline = DspPipeline::new();
        pipeline.apply_state(DspState {
            bypass: true,
            crossfade_sec: 2.0,
            preamp_db: 6.0,
            bands: vec![12.0; EQ_BAND_COUNT],
        });
        let mut processor = pipeline.create_processor(TEST_SR);

        let mut buffer: Vec<f32> = (-32..32).map(|i| (i as f32) / 33.0).collect();
        let expected = buffer.clone();

        processor.process_in_place(&mut buffer, &pipeline);

        assert_eq!(buffer, expected);
    }

    /// Пустой и нечётный по длине буферы обрабатываются безопасно.
    #[test]
    fn handles_empty_and_odd_length_buffers() {
        let pipeline = DspPipeline::new();
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 0.0,
            preamp_db: 3.0,
            bands: vec![3.0; EQ_BAND_COUNT],
        });
        let mut processor = pipeline.create_processor(TEST_SR);

        let mut empty: Vec<f32> = Vec::new();
        processor.process_in_place(&mut empty, &pipeline);
        assert!(empty.is_empty());

        let mut odd = vec![0.1, 0.2, 0.3];
        processor.process_in_place(&mut odd, &pipeline);
        assert!(odd[0].is_finite() && odd[1].is_finite());
        assert_eq!(odd[2], 0.3);
    }

    /// Плоский EQ (все полосы 0 дБ, preamp 0 дБ) в Active-режиме не искажает сигнал.
    #[test]
    fn active_flat_eq_is_unity_gain() {
        let pipeline = DspPipeline::new();
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 2.0,
            preamp_db: 0.0,
            bands: vec![0.0; EQ_BAND_COUNT],
        });
        let mut processor = pipeline.create_processor(TEST_SR);

        let mut buffer: Vec<f32> = (-64..64).map(|i| (i as f32) / 100.0).collect();
        let expected = buffer.clone();
        processor.process_in_place(&mut buffer, &pipeline);
        assert_eq!(buffer, expected);
    }

    /// Проверка АЧХ полосы 1 кГц: +6 дБ усиливает 1 кГц на ~+6 дБ и почти не влияет на 64 Гц.
    #[test]
    fn peaking_band_1khz_boosts_target_frequency() {
        let pipeline = DspPipeline::new();
        let mut bands = vec![0.0; EQ_BAND_COUNT];
        bands[5] = 6.0; // 1000 Гц
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 0.0,
            preamp_db: 0.0,
            bands,
        });

        let gain_1k = measure_gain_db(&pipeline, 1000.0, TEST_SR);
        let gain_64 = measure_gain_db(&pipeline, 64.0, TEST_SR);

        assert!(
            (gain_1k - 6.0).abs() < 0.25,
            "expected ~+6.0 dB at 1 kHz, got {gain_1k:.3} dB"
        );
        assert!(
            gain_64.abs() < 0.25,
            "expected ~0.0 dB at 64 Hz, got {gain_64:.3} dB"
        );
    }

    /// Проверка ослабления на низкой частоте 32 Гц и высокой частоте 16 кГц (точность f64).
    #[test]
    fn extreme_bands_32hz_and_16khz_cut_and_boost_accurately() {
        let pipeline = DspPipeline::new();
        let mut bands = vec![0.0; EQ_BAND_COUNT];
        bands[0] = -6.0; // 32 Гц
        bands[9] = 6.0; // 16 кГц
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 0.0,
            preamp_db: 0.0,
            bands,
        });

        let gain_32 = measure_gain_db(&pipeline, 32.0, TEST_SR);
        let gain_16k = measure_gain_db(&pipeline, 16_000.0, TEST_SR);

        assert!(
            (gain_32 - (-6.0)).abs() < 0.35,
            "expected ~-6.0 dB at 32 Hz, got {gain_32:.3} dB"
        );
        assert!(
            (gain_16k - 6.0).abs() < 0.35,
            "expected ~+6.0 dB at 16 kHz, got {gain_16k:.3} dB"
        );
    }

    /// Preamp равномерно изменяет уровень сигнала по всему спектру.
    #[test]
    fn preamp_scales_signal_level() {
        let pipeline = DspPipeline::new();
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 0.0,
            preamp_db: -6.0,
            bands: vec![0.0; EQ_BAND_COUNT],
        });

        let gain_500 = measure_gain_db(&pipeline, 500.0, TEST_SR);
        assert!(
            (gain_500 - (-6.0)).abs() < 0.15,
            "expected ~-6.0 dB from preamp, got {gain_500:.3} dB"
        );
    }

    /// Левый и правый каналы обрабатываются независимо (нет просачивания L↔R).
    #[test]
    fn stereo_channels_are_independent() {
        let pipeline = DspPipeline::new();
        let mut bands = vec![0.0; EQ_BAND_COUNT];
        bands[4] = 9.0; // 500 Гц
        pipeline.apply_state(DspState {
            bypass: false,
            crossfade_sec: 0.0,
            preamp_db: 0.0,
            bands,
        });
        let mut processor = pipeline.create_processor(TEST_SR);

        // Сигнал только в левом канале, правый — тишина.
        let mut buffer = vec![0.0_f32; 4096];
        for frame in 0..2048 {
            let t = (frame as f64) / f64::from(TEST_SR);
            buffer[frame * 2] = (2.0 * PI * 500.0 * t).sin() as f32 * 0.2;
            buffer[frame * 2 + 1] = 0.0;
        }

        processor.process_in_place(&mut buffer, &pipeline);

        for frame in 0..2048 {
            assert_eq!(buffer[frame * 2 + 1], 0.0, "right channel must stay silent");
        }
        assert!(buffer.iter().step_by(2).any(|&s| s.abs() > 0.25));
    }

    /// Нормализация клампит значения, обрезает/дополняет полосы и гасит NaN/Inf.
    #[test]
    fn state_normalization_clamps_and_sanitizes() {
        let raw = DspState {
            bypass: false,
            crossfade_sec: f32::NAN,
            preamp_db: 42.0,
            bands: vec![-20.0, f32::INFINITY, 3.5],
        };
        let norm = raw.normalized();
        assert_eq!(norm.crossfade_sec, 0.0);
        assert_eq!(norm.preamp_db, 12.0);
        assert_eq!(norm.bands.len(), EQ_BAND_COUNT);
        assert_eq!(norm.bands[0], -12.0);
        assert_eq!(norm.bands[1], 0.0);
        assert_eq!(norm.bands[2], 3.5);
        assert!(norm.bands[3..].iter().all(|&b| b == 0.0));
    }

    /// Частота выше Найквиста (например 16 кГц при 24 кГц SR) безопасно игнорируется.
    #[test]
    fn nyquist_guard_prevents_instability() {
        let coeffs = BiquadCoeffs::peaking(24_000.0, 16_000.0, EQ_PEAKING_Q, 12.0);
        assert!(!coeffs.active);
        assert_eq!(coeffs, BiquadCoeffs::identity());
    }

    /// Equal-power кроссфейд сохраняет постоянную мощность (out^2 + in^2 == 1) на всей кривой.
    #[test]
    fn equal_power_gains_preserve_power() {
        let (out0, in0) = equal_power_gains(0.0);
        assert!((out0 - 1.0).abs() < 1e-6);
        assert!(in0.abs() < 1e-6);

        let (out_mid, in_mid) = equal_power_gains(0.5);
        let power = out_mid * out_mid + in_mid * in_mid;
        assert!((power - 1.0).abs() < 1e-5);
        assert!((out_mid - in_mid).abs() < 1e-5);

        let (out1, in1) = equal_power_gains(1.0);
        assert!(out1.abs() < 1e-6);
        assert!((in1 - 1.0).abs() < 1e-6);
    }

    /// Длина кроссфейда клампится половиной трека и отключается при 0 сек или слишком коротких треках.
    #[test]
    fn compute_crossfade_frames_respects_bounds() {
        assert_eq!(compute_crossfade_frames(0.0, 180_000, 48_000), 0);
        assert_eq!(compute_crossfade_frames(2.0, 180_000, 48_000), 96_000);
        // Для 2-секундного трека 5-секундный кроссфейд ограничивается половиной (1 с = 48_000 кадров).
        assert_eq!(compute_crossfade_frames(5.0, 2_000, 48_000), 48_000);
        // Для 40-мс трека половина (20 мс) меньше MIN_CROSSFADE_MS -> 0.
        assert_eq!(compute_crossfade_frames(2.0, 40, 48_000), 0);
    }

    /// Микширование кроссфейда плавно переводит сигнал из outgoing в incoming.
    #[test]
    fn mix_crossfade_stereo_blends_outgoing_into_incoming() {
        let outgoing = vec![1.0_f32; 200]; // 100 стерео-кадров
        let incoming = vec![-1.0_f32; 200];
        let mut out = Vec::new();
        let next = mix_crossfade_stereo(&outgoing, &incoming, &mut out, 0, 100, 100);
        assert_eq!(next, 100);
        assert_eq!(out.len(), 200);
        // В начале доминирует outgoing (+1.0), в конце — incoming (-1.0), в середине ~0.0.
        assert!(out[0] > 0.99);
        assert!(out[100].abs() < 0.05);
        assert!(out[198] < -0.95);
    }
}

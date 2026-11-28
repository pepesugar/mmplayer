//! Ресемплер track_rate → device_rate на базе rubato (synchronous FFT).
//!
//! Вход и выход — интерлив f32. Ресемплер создаётся только когда частоты
//! различаются; при `track_rate == device_rate` он не создаётся (bypass).
//! Используется в decode-потоке (до ring buffer), не в realtime-пути.
//!
//! Накопление входа: продюсер кормит чанки ровно по `input_frames_next()`
//! кадров. Хвост потока на EOF прогоняется через `process_partial`
//! (`partial_len` rubato) и `flush` до опустошения (`is_drained`).

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler as RubatoResampler};

/// Целевой размер входного чанка в кадрах.
const CHUNK_SIZE: usize = 1024;

/// Ошибки ресемплера.
#[derive(Debug, Clone)]
pub enum ResamplerError {
    /// Ошибка конструирования rubato-ресемплера.
    Construction(String),
    /// Ошибка обработки чанка.
    Process(String),
}

impl std::fmt::Display for ResamplerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResamplerError::Construction(message) => {
                write!(f, "resampler construction error: {message}")
            }
            ResamplerError::Process(message) => write!(f, "resampler error: {message}"),
        }
    }
}

impl std::error::Error for ResamplerError {}

/// Ресемплер f32 (интерлив) с фиксированным размером входного чанка.
pub struct Resampler {
    inner: Fft<f32>,
    channels: usize,
    /// Скретч входного чанка (interleaved, дополненный тишиной).
    input_scratch: Vec<f32>,
    /// Скретч выходного чанка (interleaved).
    output_scratch: Vec<f32>,
}

impl Resampler {
    /// Создаёт ресемплер.
    ///
    /// `Ok(None)` — bypass: частоты совпадают (или нулевые), ресемплер не нужен.
    /// `Ok(Some(_))` — готовый ресемплер. Ошибка конструирования — `Err`.
    pub fn new(track_rate: u32, device_rate: u32, channels: usize) -> Result<Option<Self>, ResamplerError> {
        if track_rate == device_rate || track_rate == 0 || device_rate == 0 || channels == 0 {
            return Ok(None);
        }

        let inner = Fft::<f32>::new(
            track_rate as usize,
            device_rate as usize,
            CHUNK_SIZE,
            channels,
            FixedSync::Input,
        )
        .map_err(|err| ResamplerError::Construction(err.to_string()))?;

        Ok(Some(Self {
            inner,
            channels,
            input_scratch: Vec::new(),
            output_scratch: Vec::new(),
        }))
    }

    /// Сколько кадров (интерлив) нужно для следующего вызова `process`.
    pub fn input_frames_next(&self) -> usize {
        self.inner.input_frames_next()
    }

    /// Сколько кадров будет в выходе следующего вызова обработки.
    pub fn output_frames_next(&self) -> usize {
        self.inner.output_frames_next()
    }

    /// Максимальный размер выходного чанка в кадрах.
    pub fn output_frames_max(&self) -> usize {
        self.inner.output_frames_max()
    }

    /// Задержка ресемплера в выходных кадрах (учитывается в расчёте позиции).
    pub fn output_delay(&self) -> usize {
        self.inner.output_delay()
    }

    /// Сбрасывает состояние (вызывается при seek).
    pub fn reset(&mut self) {
        self.inner.reset();
    }

    /// `true`, когда внутренний буфер опустошён и хвост полностью выдан.
    pub fn is_drained(&self) -> bool {
        self.output_frames_next() == 0
    }

    /// Обрабатывает чанк из ровно `input_frames_next()` кадров (интерлив).
    pub fn process(&mut self, input: &[f32]) -> Result<Vec<f32>, ResamplerError> {
        let frames = input.len() / self.channels;
        self.process_partial(input, frames)
    }

    /// Хвост потока (EOF): `valid_frames` валидных кадров из `input`,
    /// недостающие до `input_frames_next()` дополняются тишиной.
    pub fn process_partial(
        &mut self,
        input: &[f32],
        valid_frames: usize,
    ) -> Result<Vec<f32>, ResamplerError> {
        let needed_frames = self.inner.input_frames_next();
        let channels = self.channels;
        let valid_frames = valid_frames.min(needed_frames);

        // Входной скретч всегда полного размера; невалидный хвост — тишина.
        self.input_scratch.clear();
        self.input_scratch.resize(needed_frames * channels, 0.0);
        let copy_samples = valid_frames * channels;
        let take = input.len().min(copy_samples);
        self.input_scratch[..take].copy_from_slice(&input[..take]);

        let input_adapter = InterleavedSlice::new(&self.input_scratch, channels, needed_frames)
            .map_err(|err| ResamplerError::Process(err.to_string()))?;

        let out_capacity = self.inner.output_frames_max();
        self.output_scratch.clear();
        self.output_scratch.resize(out_capacity * channels, 0.0);
        let mut output_adapter =
            InterleavedSlice::new_mut(&mut self.output_scratch, channels, out_capacity)
                .map_err(|err| ResamplerError::Process(err.to_string()))?;

        // partial_len только для неполного чанка: полный чанк обрабатывается без паддинга.
        let indexing = if valid_frames == needed_frames {
            None
        } else {
            Some(Indexing::new().partial_len(valid_frames))
        };

        let (_consumed, produced) = self
            .inner
            .process_into_buffer(&input_adapter, &mut output_adapter, indexing.as_ref())
            .map_err(|err| ResamplerError::Process(err.to_string()))?;

        let mut result = Vec::with_capacity(produced * channels);
        result.extend_from_slice(&self.output_scratch[..produced * channels]);
        Ok(result)
    }

    /// Выталкивает хвост: один чанк тишины с `partial_len = 0`.
    /// Вызывать в цикле, пока [`Self::is_drained`] не вернёт `true`.
    pub fn flush(&mut self) -> Result<Vec<f32>, ResamplerError> {
        self.process_partial(&[], 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прогоняет сигнал через ресемплер целиком: полные чанки + частичный хвост + flush.
    /// Возвращает (число выходных кадров, число поданных входных кадров).
    fn resample_all(resampler: &mut Resampler, input: &[f32]) -> (usize, usize) {
        let channels = 2;
        let mut offset = 0usize;
        let mut submitted_frames = 0usize;
        let mut output_frames = 0usize;

        while offset < input.len() {
            let need = resampler.input_frames_next();
            let available = (input.len() - offset) / channels;
            if available >= need {
                let chunk = &input[offset..offset + need * channels];
                offset += need * channels;
                submitted_frames += need;
                output_frames += resampler.process(chunk).expect("чанк должен обрабатываться").len() / channels;
            } else {
                let chunk = &input[offset..];
                offset = input.len();
                submitted_frames += available;
                output_frames += resampler
                    .process_partial(chunk, available)
                    .expect("частичный чанк должен обрабатываться")
                    .len()
                    / channels;
            }
        }

        // Выталкивание хвоста тишиной до опустошения (с ограничением на всякий случай).
        let mut flush_calls = 0;
        while !resampler.is_drained() && flush_calls < 64 {
            submitted_frames += resampler.input_frames_next();
            output_frames += resampler.flush().expect("flush должен обрабатываться").len() / channels;
            flush_calls += 1;
        }

        (output_frames, submitted_frames)
    }

    /// 44100 → 48000: длина выхода ≈ вход × ratio с допуском ±delay.
    #[test]
    fn resamples_44100_to_48000() {
        let mut resampler = Resampler::new(44100, 48000, 2)
            .expect("частоты различаются — ресемплер должен создаваться")
            .expect("ресемплер не должен быть None");
        let delay = resampler.output_delay();
        assert!(delay > 0, "у FFT-ресемплера должна быть ненулевая задержка");

        let input_frames = 44100;
        let input: Vec<f32> = (0..input_frames)
            .flat_map(|frame| {
                let t = frame as f32 / 44100.0;
                let sample = (t * 1000.0 * 2.0 * std::f32::consts::PI).sin() * 0.8;
                [sample, -sample]
            })
            .collect();

        let (output_frames, submitted_frames) = resample_all(&mut resampler, &input);

        let expected = (submitted_frames as f64 * 48000.0 / 44100.0).round() as i64;
        let deviation = (output_frames as i64 - expected).abs();
        assert!(
            deviation <= delay as i64 + 8,
            "выход {output_frames} кадров, ожидалось ~{expected} (±delay {delay})"
        );

        // В выходе есть не нулевой сигнал.
        assert!(output_frames > 40000);
    }

    /// Совпадающие частоты: ресемплер не создаётся (bypass).
    #[test]
    fn bypass_when_rates_equal() {
        let result = Resampler::new(48000, 48000, 2).expect("конструирование не должно падать");
        assert!(result.is_none(), "при равных частотах ресемплер не нужен");

        let zero = Resampler::new(0, 48000, 2).expect("нулевая частота — безопасный bypass");
        assert!(zero.is_none());
    }

    /// Reset возвращает накопленное состояние: после reset можно декодировать заново.
    #[test]
    fn reset_clears_state() {
        let mut resampler = Resampler::new(44100, 48000, 2)
            .expect("создание должно работать")
            .expect("ресемплер не должен быть None");

        let input: Vec<f32> = vec![0.5; resampler.input_frames_next() * 2];
        let first = resampler.process(&input).expect("чанк должен обрабатываться");
        assert!(!first.is_empty());

        resampler.reset();
        let after_reset = resampler.process(&input).expect("чанк после reset должен обрабатываться");
        // После reset выход воспроизводим (задержка та же, размер тот же).
        assert_eq!(first.len(), after_reset.len());
    }
}

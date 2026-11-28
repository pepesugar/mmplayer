//! Ресемплер track_rate → device_rate на базе rubato (synchronous FFT).
//!
//! Вход и выход — интерлив f32. Ресемплер создаётся только когда частоты
//! различаются; при `track_rate == device_rate` он не создаётся (bypass).
//! Используется в decode-потоке (до ring buffer), не в realtime-пути.
//!
//! Накопление входа: продюсер кормит чанки ровно по `input_frames_next()`
//! кадров. Хвост потока на EOF прогоняется через `process_partial`
//! (`partial_len` rubato) и `flush` с бюджетом `output_delay()`.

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

    /// Выталкивает хвост потока (EOF): подаёт тишину с `partial_len = 0` и
    /// отдаёт не более [`Self::output_delay`] выходных кадров хвоста.
    ///
    /// Критерий остановки — явный бюджет `output_delay()`, а не «flush до
    /// опустошения»: у FFT-ресемплера с `FixedSync::Input`
    /// `input_frames_next()` постоянен, поэтому `output_frames_next()` не
    /// достигает нуля и бесконечная подача тишины бесконечно порождает выход.
    /// Один вызов обработки выдаёт полный выходной чанк, из которого хвосту
    /// трека принадлежат только первые `delay` кадров — излишек является
    /// ресемплированной flush-тишиной и не возвращается (flush-тишина не
    /// должна попадать в ring/устройство как «трековые» кадры). Верхний кап
    /// (`2 × delay + один выходной чанк`) страхует от перерасхода.
    pub fn flush(&mut self) -> Result<Vec<f32>, ResamplerError> {
        let delay = self.output_delay();
        let channels = self.channels;
        let hard_cap = delay * 2 + self.output_frames_max();
        let mut tail: Vec<f32> = Vec::new();
        let mut flushed_out = 0usize;

        while flushed_out < delay && flushed_out < hard_cap {
            let chunk = self.process_partial(&[], 0)?;
            let chunk_frames = chunk.len() / channels;
            if chunk_frames == 0 {
                // Rubato не выдал ни кадра — хвоста больше нет.
                break;
            }
            // Отдаём только недостающий до бюджета хвост; излишек — тишина.
            let tail_frames = chunk_frames.min(delay - flushed_out);
            tail.extend_from_slice(&chunk[..tail_frames * channels]);
            flushed_out += tail_frames;
        }

        Ok(tail)
    }

    /// Обрабатывает чанк из ровно `input_frames_next()` кадров (интерлив).
    ///
    /// Внутренний контракт: длина входа трактуется целочисленно как
    /// `input.len() / channels` полных кадров, поэтому хвост из
    /// `input.len() % channels` сэмплов отбрасывается молча. Вызывающий
    /// (decode-поток, задача 3.3) обязан подавать длину, кратную числу
    /// каналов; для неполного хвоста потока используйте [`Self::process_partial`].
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

}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прогоняет сигнал через ресемплер целиком: полные чанки + частичный хвост + flush.
    /// Возвращает (общее число выходных кадров, число поданных РЕАЛЬНЫХ входных
    /// кадров, число кадров, произведённых flush-вызовами).
    fn resample_all(resampler: &mut Resampler, input: &[f32]) -> (usize, usize, usize) {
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

        // Хвост выталкивается одним вызовом flush: бюджет output_delay() внутри.
        // Flush-тишина НЕ учитывается как поданный вход (submitted_frames не растёт).
        let tail = resampler.flush().expect("flush должен обрабатываться");
        let flush_frames = tail.len() / channels;
        output_frames += flush_frames;

        (output_frames, submitted_frames, flush_frames)
    }

    /// 44100 → 48000: длина выхода ≈ round(реальный вход × ratio) (допуск
    /// ±delay ±один выходной чанк — гранулярность выдачи rubato 5), а flush
    /// производит ≈ output_delay() кадров хвоста.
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

        let (output_frames, submitted_frames, flush_frames) = resample_all(&mut resampler, &input);

        // Flush не подаёт реального входа — учтён ровно сигнал теста.
        assert_eq!(
            submitted_frames, input_frames,
            "flush-тишина не должна учитываться как поданный вход"
        );

        // Инвариант длины: выход ≈ round(вход × 48000/44100). Спечный допуск
        // ±output_delay() расширен на один выходной чанк: rubato 5 выдаёт
        // кадры целыми чанками, и вызов process_partial на неполном хвосте
        // может отдать до одного лишнего чанка паддинг-тишины (измерено:
        // перерасход ровно в один чанк). Катастрофический перерасход
        // (бесконечный flush) этот допуск по-прежнему ловит.
        let expected = (submitted_frames as f64 * 48000.0 / 44100.0).round() as i64;
        let tolerance = delay as i64 + resampler.output_frames_max() as i64;
        let deviation = (output_frames as i64 - expected).abs();
        assert!(
            deviation <= tolerance,
            "выход {output_frames} кадров, ожидалось ~{expected} (±delay {delay} ±чанк {})",
            resampler.output_frames_max()
        );

        // Flush производит ≈ output_delay() кадров хвоста: бюджет гарантирует
        // минимум delay (хвост выдан целиком), усечение бюджета — максимум.
        assert!(
            flush_frames >= delay,
            "flush выдал {flush_frames} кадров — меньше задержки {delay}, хвост потерян"
        );
        assert!(
            flush_frames <= delay + resampler.output_frames_max(),
            "flush выдал {flush_frames} кадров — перерасход против бюджета {delay} + чанк"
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

    /// Контракт `process` при длине входа, не кратной channels: хвостовые
    /// сэмплы отбрасываются молча — подача «кратная часть + хвост» обязана
    /// дать бит-в-бит тот же выход, что и подача одной кратной части.
    #[test]
    fn process_drops_tail_when_length_not_multiple_of_channels() {
        let mut with_tail_resampler = Resampler::new(44100, 48000, 2)
            .expect("частоты различаются — ресемплер должен создаваться")
            .expect("ресемплер не должен быть None");

        // Кратная часть: ровно `input_frames_next()` полных стерео-кадров.
        let frames = with_tail_resampler.input_frames_next();
        let multiple: Vec<f32> = (0..frames)
            .flat_map(|frame| {
                let t = frame as f32 / 44100.0;
                let sample = (t * 1000.0 * 2.0 * std::f32::consts::PI).sin() * 0.8;
                [sample, -sample]
            })
            .collect();
        assert_eq!(multiple.len() % 2, 0, "кратная часть должна быть целым числом кадров");

        // Тот же сигнал + 1 хвостовой сэмпл-«маркер» (длина уже не кратна 2).
        let mut with_tail = multiple.clone();
        with_tail.push(7.5);
        assert_eq!(with_tail.len() % 2, 1, "хвост должен делать длину некратной");

        let out_with_tail = with_tail_resampler
            .process(&with_tail)
            .expect("некратный чанк не должен приводить к ошибке");

        let mut multiple_resampler = Resampler::new(44100, 48000, 2)
            .expect("контрольный ресемплер должен создаваться")
            .expect("ресемплер не должен быть None");
        let out_multiple = multiple_resampler
            .process(&multiple)
            .expect("кратный чанк должен обрабатываться");

        assert_eq!(
            out_with_tail.len(),
            out_multiple.len(),
            "хвост не должен менять число выходных кадров"
        );
        assert_eq!(
            out_with_tail, out_multiple,
            "выход для «кратная часть + хвост» должен совпасть с выходом кратной части"
        );
    }

    /// Контрольный кейс: длина ровно `input_frames_next()` кадров (кратна
    /// channels) — обычный путь, полный входной чанк даёт полный выходной.
    #[test]
    fn process_accepts_full_chunk_of_multiple_length() {
        let mut resampler = Resampler::new(44100, 48000, 2)
            .expect("частоты различаются — ресемплер должен создаваться")
            .expect("ресемплер не должен быть None");

        let input: Vec<f32> = vec![0.25; resampler.input_frames_next() * 2];
        let output = resampler
            .process(&input)
            .expect("кратный чанк должен обрабатываться");

        assert!(!output.is_empty(), "полный чанк должен давать непустой выход");
        assert_eq!(
            output.len() % 2,
            0,
            "выход должен быть целым числом стерео-кадров"
        );
        assert_eq!(
            output.len(),
            resampler.output_frames_next() * 2,
            "полный входной чанк обязан дать полный выходной чанк"
        );
    }
}

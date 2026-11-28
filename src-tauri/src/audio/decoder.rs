//! Обёртка symphonia: открытие файла, последовательное декодирование
//! в interleaved stereo f32 и sample-accurate seek.
//!
//! Выход декодера всегда стерео на исходной частоте дискретизации:
//! mono дублируется в оба канала, >2 каналов усредняются. Ресемплинг
//! выполняется отдельным модулем [`super::resampler`].

use std::fmt;
use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};
use symphonia_opus::OpusDecoder;

/// Ошибки декодера.
#[derive(Debug, Clone)]
pub enum DecoderError {
    /// Файл не удалось открыть или прочитать.
    Io(String),
    /// В контейнере нет декодируемой аудиодорожки.
    NoAudioTrack,
    /// Ошибка демуксера/декодера symphonia (decode/seek/unsupported/limit).
    Symphonia(String),
}

impl fmt::Display for DecoderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecoderError::Io(message) => write!(f, "io error: {message}"),
            DecoderError::NoAudioTrack => write!(f, "no decodable audio track"),
            DecoderError::Symphonia(message) => write!(f, "symphonia error: {message}"),
        }
    }
}

impl std::error::Error for DecoderError {}

impl From<std::io::Error> for DecoderError {
    fn from(err: std::io::Error) -> Self {
        DecoderError::Io(err.to_string())
    }
}

impl From<SymphoniaError> for DecoderError {
    fn from(err: SymphoniaError) -> Self {
        match err {
            SymphoniaError::IoError(io_err) => DecoderError::Io(io_err.to_string()),
            other => DecoderError::Symphonia(other.to_string()),
        }
    }
}

/// Результат одного шага декодирования.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeStep {
    /// Декодирован очередной чанк (записан в выходной вектор).
    Chunk,
    /// Конец потока.
    End,
}

/// Декодер одного аудиофайла.
pub struct Decoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    sample_rate: u32,
    duration_ms: i64,
    /// Планарный скретч для конвертации в f32 между пакетами (переиспользуется).
    scratch: Vec<f32>,
    eos: bool,
}

impl Decoder {
    /// Открывает файл и создаёт декодер дефолтной аудиодорожки.
    ///
    /// Реестр кодеков включает стандартный набор symphonia плюс pure-Rust
    /// Opus из `symphonia-opus`, зарегистрированный на `Tier::Fallback`
    /// (будущая first-party реализация Opus вытеснит его автоматически).
    pub fn open(path: &Path) -> Result<Self, DecoderError> {
        let source = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());

        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(extension);
        }

        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(DecoderError::from)?;

        let track = format
            .default_track(TrackType::Audio)
            .ok_or(DecoderError::NoAudioTrack)?;

        let codec_params = track.codec_params.clone().ok_or(DecoderError::NoAudioTrack)?;
        let audio_params = match codec_params {
            CodecParameters::Audio(params) => params,
            _ => return Err(DecoderError::NoAudioTrack),
        };

        let track_id = track.id;
        let time_base = track.time_base;
        let sample_rate = audio_params.sample_rate.unwrap_or(0);
        let duration_ms = track_duration_ms(track);

        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);

        let decoder = registry
            .make_audio_decoder(&audio_params, &AudioDecoderOptions::default())
            .map_err(DecoderError::from)?;

        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            sample_rate,
            duration_ms,
            scratch: Vec::new(),
            eos: false,
        })
    }

    /// Декодирует следующий пакет в interleaved stereo f32.
    ///
    /// На выходе всегда два канала: mono дублируется, каналы >2 усредняются.
    /// Конец потока — `Ok(DecodeStep::End)` (ошибкой не считается, паник нет);
    /// недекодируемые пакеты пропускаются.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<DecodeStep, DecoderError> {
        if self.eos {
            return Ok(DecodeStep::End);
        }

        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    self.eos = true;
                    return Ok(DecodeStep::End);
                }
                Err(SymphoniaError::IoError(ref err)) if err.kind() == ErrorKind::UnexpectedEof => {
                    self.eos = true;
                    return Ok(DecodeStep::End);
                }
                Err(err) => return Err(DecoderError::from(err)),
            };

            // Пакеты не-аудиодорожек пропускаем.
            if packet.track_id != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let frames = decoded.frames();
                    let planes = decoded.num_planes();
                    decoded.copy_to_vec_interleaved::<f32>(&mut self.scratch);
                    mix_to_stereo(out, &self.scratch, frames, planes);
                    return Ok(DecodeStep::Chunk);
                }
                // Пакет не поддаётся декодированию — отбрасываем, продолжаем со следующего.
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(SymphoniaError::IoError(ref err)) if err.kind() == ErrorKind::UnexpectedEof => {
                    self.eos = true;
                    return Ok(DecodeStep::End);
                }
                Err(err) => return Err(DecoderError::from(err)),
            }
        }
    }

    /// Точный seek на `position_ms`. Возвращает фактический `actual_ts`
    /// в тиках time_base дорожки (для пересчёта позиции см. [`Self::time_base`]).
    pub fn seek(&mut self, position_ms: i64) -> Result<u64, DecoderError> {
        let time = Time::from_millis(position_ms);
        let seeked_to = self
            .format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: None })
            .map_err(DecoderError::from)?;

        // Требование FormatReader: после seek декодеры сбрасываются.
        self.decoder.reset();
        self.eos = false;
        Ok(u64::try_from(seeked_to.actual_ts.get()).unwrap_or(0))
    }

    /// Длительность трека в мс (0 — если контейнер её не сообщает).
    pub fn duration_ms(&self) -> i64 {
        self.duration_ms
    }

    /// Частота дискретизации исходного трека в Гц (0 — если не определена).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// TimeBase дорожки: переводит тики `actual_ts` из [`Self::seek`] в секунды.
    pub fn time_base(&self) -> Option<TimeBase> {
        self.time_base
    }
}

/// Длительность трека в мс из метаданных контейнера:
/// сначала `duration` в тиках time_base, затем `num_frames`.
fn track_duration_ms(track: &Track) -> i64 {
    let Some(time_base) = track.time_base else {
        return 0;
    };

    if let Some(duration) = track.duration {
        if let Some(time) = time_base.calc_duration(duration) {
            return i64::try_from(time.as_millis()).unwrap_or(0);
        }
    }

    if let Some(num_frames) = track.num_frames {
        let ticks = i64::try_from(num_frames).unwrap_or(i64::MAX);
        if let Some(time) = time_base.calc_time(Timestamp::new(ticks)) {
            return i64::try_from(time.as_millis()).unwrap_or(0);
        }
    }

    0
}

/// Преобразует интерлив f32-скретч (исходные каналы) в стерео:
/// mono → дублирование, >2 каналов → усреднение по N.
fn mix_to_stereo(out: &mut Vec<f32>, scratch: &[f32], frames: usize, planes: usize) {
    out.clear();
    if frames == 0 || planes == 0 {
        return;
    }

    match planes {
        1 => {
            out.reserve(frames * 2);
            for frame in 0..frames {
                let sample = scratch[frame];
                out.push(sample);
                out.push(sample);
            }
        }
        2 => {
            out.extend_from_slice(scratch);
        }
        _ => {
            let plane_count = planes as f32;
            out.reserve(frames * 2);
            for frame in 0..frames {
                let base = frame * planes;
                let mut sum = 0.0f32;
                for plane in 0..planes {
                    sum += scratch[base + plane];
                }
                let mixed = sum / plane_count;
                out.push(mixed);
                out.push(mixed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    const SAMPLE_RATE: u32 = 48000;
    const FRAMES: usize = 48000;

    /// Генерирует WAV-фикстуру: 44-байтный RIFF-заголовок + PCM16 стерео.
    fn write_wav_fixture(file_name: &str, sample_rate: u32, frames: usize) -> PathBuf {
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
        bytes.extend_from_slice(&(sample_rate * 4).to_le_bytes()); // byte rate
        bytes.extend_from_slice(&4u16.to_le_bytes()); // block align
        bytes.extend_from_slice(&16u16.to_le_bytes()); // бит на сэмпл
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());

        for frame in 0..frames {
            let t = frame as f32 / sample_rate as f32;
            let left = (t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 0.5;
            let right = -left;
            bytes.extend_from_slice(&((left * 32767.0) as i16).to_le_bytes());
            bytes.extend_from_slice(&((right * 32767.0) as i16).to_le_bytes());
        }

        std::fs::write(&path, bytes).expect("тестовая фиксура должна записываться");
        path
    }

    /// Полное декодирование до конца потока: длина, стерео, содержимое, EoS.
    #[test]
    fn decode_full_stream_to_end_of_stream() {
        let path = write_wav_fixture("mmplayer_decode_full.wav", SAMPLE_RATE, FRAMES);
        let mut decoder = Decoder::open(&path).expect("фикстура должна открываться");
        assert_eq!(decoder.sample_rate(), SAMPLE_RATE);
        assert!(
            (995..=1005).contains(&decoder.duration_ms()),
            "длительность секундной фиксуры ≈ 1000 мс, получено {}",
            decoder.duration_ms()
        );

        let mut all_samples: Vec<f32> = Vec::new();
        let mut chunk_count = 0;
        loop {
            let mut chunk: Vec<f32> = Vec::new();
            let step = decoder
                .next_chunk(&mut chunk)
                .expect("декодирование валидного файла не должно падать");
            match step {
                DecodeStep::Chunk => {
                    assert_eq!(chunk.len() % 2, 0, "выход должен быть стерео");
                    all_samples.extend_from_slice(&chunk);
                    chunk_count += 1;
                }
                DecodeStep::End => break,
            }
        }
        assert!(chunk_count > 0, "должен быть хотя бы один чанк");
        assert_eq!(all_samples.len() / 2, FRAMES, "число кадров должно совпадать");

        // Есть реальный звук и каналы в противофазе (правый = -левый).
        let non_zero: Vec<(f32, f32)> = all_samples
            .chunks_exact(2)
            .map(|pair| (pair[0], pair[1]))
            .filter(|(left, _)| left.abs() > 0.1)
            .collect();
        assert!(non_zero.len() > 1000, "в фиксуре должен быть не нулевой сигнал");
        for (left, right) in non_zero.iter().take(100) {
            assert!((left + right).abs() < 1e-5, "каналы должны быть в противофазе");
        }

        // После EoS повторный вызов снова возвращает End без паники.
        let mut chunk: Vec<f32> = Vec::new();
        assert_eq!(
            decoder.next_chunk(&mut chunk).expect("повторный вызов после EoS безопасен"),
            DecodeStep::End
        );
    }

    /// Seek в середину: actual_ts валиден, остаток декодируется корректно.
    #[test]
    fn seek_repositions_and_decodes_remainder() {
        let path = write_wav_fixture("mmplayer_decode_seek.wav", SAMPLE_RATE, FRAMES);
        let mut decoder = Decoder::open(&path).expect("фикстура должна открываться");

        let actual_ts = decoder
            .seek(500)
            .expect("seek внутри трека должен succeed");
        assert!(actual_ts > 0, "actual_ts не должен быть нулевым");

        let mut total_frames = 0;
        loop {
            let mut chunk: Vec<f32> = Vec::new();
            match decoder
                .next_chunk(&mut chunk)
                .expect("декодирование после seek не должно падать")
            {
                DecodeStep::Chunk => total_frames += chunk.len() / 2,
                DecodeStep::End => break,
            }
        }

        // Ожидается ~24000 кадров (половина трека); допуск — гранулярность пакетов.
        assert!(
            (19000..=27000).contains(&total_frames),
            "после seek на 500 мс ожидалось ~24000 кадров, получено {total_frames}"
        );
    }

    /// Открытие несуществующего файла — ошибка Io, без паники.
    #[test]
    fn open_missing_file_returns_error() {
        let result = Decoder::open(Path::new("mmplayer_definitely_missing.wav"));
        assert!(matches!(result, Err(DecoderError::Io(_))));
    }

    /// mix_to_stereo: mono-вход (1 plane) дублируется в оба канала —
    /// левый и правый каждого кадра равны исходному сэмплу.
    #[test]
    fn mix_to_stereo_duplicates_mono_to_both_channels() {
        let mono: Vec<f32> = vec![0.0, 0.25, -0.5, 1.0, -1.0, 0.125];
        let mut out: Vec<f32> = Vec::new();

        mix_to_stereo(&mut out, &mono, mono.len(), 1);

        assert_eq!(out.len(), mono.len() * 2, "выход — стерео (2 сэмпла на кадр)");
        for (frame, &sample) in mono.iter().enumerate() {
            assert_eq!(out[frame * 2], sample, "левый канал кадра {frame} должен повторять исходный сэмпл");
            assert_eq!(
                out[frame * 2 + 1], sample,
                "правый канал кадра {frame} должен повторять исходный сэмпл"
            );
        }
    }

    /// mix_to_stereo: вход >2 каналов (6ch) усредняется в стерео —
    /// каждый выходной канал равен сумме сэмплов кадра, делённой на число
    /// planes (ожидаемые значения посчитаны независимо от кода).
    #[test]
    fn mix_to_stereo_averages_more_than_two_channels() {
        const FRAMES: usize = 3;
        const PLANES: usize = 6;
        // Значения кадров — целые: суммы (15, 51, 87) и частные (2.5, 8.5,
        // 14.5) представимы в f32 точно, сравнение без эпсилона корректно.
        let scratch: Vec<f32> = (0..FRAMES * PLANES).map(|index| index as f32).collect();
        let mut out: Vec<f32> = Vec::new();

        mix_to_stereo(&mut out, &scratch, FRAMES, PLANES);

        assert_eq!(out.len(), FRAMES * 2, "выход — стерео (2 сэмпла на кадр)");
        let expected: [f32; FRAMES] = [2.5, 8.5, 14.5];
        for frame in 0..FRAMES {
            assert_eq!(out[frame * 2], expected[frame], "левый канал кадра {frame} — усреднение 6 planes");
            assert_eq!(
                out[frame * 2 + 1], expected[frame],
                "правый канал кадра {frame} — усреднение 6 planes"
            );
        }
    }

    /// mix_to_stereo: стерео-вход (2 planes) копится без изменений.
    #[test]
    fn mix_to_stereo_passes_stereo_through() {
        let stereo: Vec<f32> = vec![0.5, -0.5, 0.25, -0.75, 1.0, -1.0];
        let mut out: Vec<f32> = Vec::new();

        mix_to_stereo(&mut out, &stereo, stereo.len() / 2, 2);

        assert_eq!(out, stereo, "стерео-вход должен попадать в выход без изменений");
    }

    /// mix_to_stereo: пустой вход (frames = 0 или planes = 0) очищает
    /// выход и не паникует.
    #[test]
    fn mix_to_stereo_clears_output_on_empty_input() {
        let mut out: Vec<f32> = vec![0.5, -0.5];

        mix_to_stereo(&mut out, &[], 0, 2);
        assert!(out.is_empty(), "frames = 0 должен очистить выход");

        mix_to_stereo(&mut out, &[], 4, 0);
        assert!(out.is_empty(), "planes = 0 должен очистить выход");
    }
}

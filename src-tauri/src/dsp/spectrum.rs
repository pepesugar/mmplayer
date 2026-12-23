//! Спектроанализатор для визуального параметрического эквалайзера.
//!
//! Живёт в `Shared` плеера за `Mutex`: decode-поток через
//! [`SpectrumAnalyzer::push_interleaved`] подмешивает сэмплы, уходящие в
//! ring buffer (выходной тракт), и раз в ~33 мс пересчитывает спектр;
//! выделенный spectrum-поток отдаёт готовые бины фронту событием `spectrum`.
//! Аудио-колбэк (cpal) в анализе НЕ участвует.
//!
//! FFT — собственный итеративный radix-2 (размер — степень двойки): новый
//! крейт не нужен, а размер и формулы тривиально покрываются тестами.
//! Бины наружу отдаются логарифмически распределёнными от 20 Гц до 20 кГц
//! (ось канваса EQ логарифмическая — фронт мапит их без пересчётов).

use std::time::{Duration, Instant};

/// Размер FFT (степень двойки).
pub const SPECTRUM_FFT_SIZE: usize = 2048;

/// Число выдаваемых наружу бинов (логарифмическая сетка 20 Гц .. 20 кГц).
pub const SPECTRUM_BIN_COUNT: usize = 256;

/// Нижняя граница отображаемого спектра, Гц.
pub const SPECTRUM_MIN_HZ: f64 = 20.0;

/// Верхняя граница отображаемого спектра, Гц.
pub const SPECTRUM_MAX_HZ: f64 = 20_000.0;

/// Нижняя граница бинов по уровню, дБ (тишина прижимается к этому значению).
pub const SPECTRUM_MIN_DB: f32 = -60.0;

/// Период пересчёта спектра (≈30 Гц — плавно и без лишней нагрузки).
const COMPUTE_INTERVAL: Duration = Duration::from_millis(33);

/// Спектроанализатор: кольцевой буфер моно-микса + FFT + лог-бины в дБ.
pub struct SpectrumAnalyzer {
    /// Кольцевой буфер сэмплов (моно-микс стерео), длина `SPECTRUM_FFT_SIZE`.
    samples: Vec<f32>,
    /// Позиция записи в кольцевой буфер.
    write_pos: usize,
    /// Окно Ханна (предвычислено).
    window: Vec<f32>,
    /// Сумма окна — нормировка амплитуды (полно шкальный синус ≈ 0 дБ).
    window_sum: f32,
    /// Буферы FFT (переиспользуются, аллокации только при создании).
    re: Vec<f32>,
    im: Vec<f32>,
    /// Последний расчётный спектр, дБ, `SPECTRUM_BIN_COUNT` значений.
    bins_db: Vec<f32>,
    /// Частота последнего расчёта (для частотной сетки бинов), Гц.
    sample_rate: u32,
    /// Момент последнего пересчёта (троттлинг `COMPUTE_INTERVAL`).
    last_compute: Option<Instant>,
    /// Флаг: в буфер ещё не поступало ни одного сэмпла.
    empty: bool,
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let window: Vec<f32> = (0..SPECTRUM_FFT_SIZE)
            .map(|n| {
                // Ханн: 0.5 * (1 - cos(2πn/(N-1))).
                let x = std::f64::consts::TAU * n as f64 / (SPECTRUM_FFT_SIZE - 1) as f64;
                (0.5 * (1.0 - x.cos())) as f32
            })
            .collect();
        let window_sum = window.iter().sum();
        Self {
            samples: vec![0.0; SPECTRUM_FFT_SIZE],
            write_pos: 0,
            window,
            window_sum,
            re: vec![0.0; SPECTRUM_FFT_SIZE],
            im: vec![0.0; SPECTRUM_FFT_SIZE],
            bins_db: vec![SPECTRUM_MIN_DB; SPECTRUM_BIN_COUNT],
            sample_rate: 0,
            last_compute: None,
            empty: true,
        }
    }

    /// Подмешивает интерлив-стерео сэмплы (пары L/R) в кольцевой буфер
    /// моно-миксом. Нечётный хвост игнорируется (не полный кадр).
    pub fn push_interleaved(&mut self, samples: &[f32]) {
        if samples.len() < 2 {
            return;
        }
        self.empty = false;
        let frames = samples.len() / 2;
        for frame in 0..frames {
            let mono = (samples[frame * 2] + samples[frame * 2 + 1]) * 0.5;
            self.samples[self.write_pos] = mono;
            self.write_pos = (self.write_pos + 1) % SPECTRUM_FFT_SIZE;
        }
    }

    /// Пересчитывает спектр, если с прошлого раза прошло `COMPUTE_INTERVAL`.
    /// `rate == 0` (устройство не открыто) — бездействие.
    pub fn compute_if_due(&mut self, rate: u32, now: Instant) {
        if rate == 0 {
            return;
        }
        self.sample_rate = rate;
        if let Some(last) = self.last_compute {
            if now.duration_since(last) < COMPUTE_INTERVAL {
                return;
            }
        }
        self.last_compute = Some(now);
        self.compute();
    }

    /// Последние рассчитанные бины, дБ (`SPECTRUM_MIN_DB` .. 0).
    pub fn bins_db(&self) -> &[f32] {
        &self.bins_db
    }

    /// Полный пересчёт: окно → FFT → амплитуды → лог-сетка 20 Гц .. 20 кГц.
    fn compute(&mut self) {
        if self.empty || self.sample_rate == 0 {
            // Ничего не проигрывалось — тишина.
            self.bins_db.fill(SPECTRUM_MIN_DB);
            return;
        }
        // Разворачиваем кольцевой буфер в хронологическом порядке.
        let n = SPECTRUM_FFT_SIZE;
        let pos = self.write_pos;
        for i in 0..n {
            let sample = self.samples[(pos + i) % n];
            self.re[i] = sample * self.window[i];
            self.im[i] = 0.0;
        }
        fft_in_place(&mut self.re, &mut self.im);

        // Амплитуды половины спектра, нормированные окном (синус 1.0 → 0 дБ).
        let half = n / 2;
        let nyquist_hz = self.sample_rate as f64 / 2.0;
        let top_hz = SPECTRUM_MAX_HZ.min(nyquist_hz);
        for bin in 0..SPECTRUM_BIN_COUNT {
            // Лог-сетка: bin 0 → 20 Гц, последний → 20 кГц (или Nyquist).
            let t = bin as f64 / (SPECTRUM_BIN_COUNT - 1) as f64;
            let freq = SPECTRUM_MIN_HZ * (top_hz / SPECTRUM_MIN_HZ).powf(t);
            let exact_bin = freq * n as f64 / self.sample_rate as f64;
            let low = exact_bin.floor().max(0.0) as usize;
            let high = (low + 1).min(half - 1);
            let frac = (exact_bin - low as f64).clamp(0.0, 1.0) as f32;
            let mag_low = magnitude_db(self.re[low], self.im[low], self.window_sum);
            let mag_high = magnitude_db(self.re[high], self.im[high], self.window_sum);
            let db = mag_low + (mag_high - mag_low) * frac;
            self.bins_db[bin] = db.clamp(SPECTRUM_MIN_DB, 0.0);
        }
    }

    /// Частота бина по индексу (для тестов): обратная лог-сетка, Гц.
    #[cfg(test)]
    pub(crate) fn bin_freq(&self, bin: usize) -> f64 {
        let nyquist_hz = self.sample_rate as f64 / 2.0;
        let top_hz = SPECTRUM_MAX_HZ.min(nyquist_hz);
        let t = bin as f64 / (SPECTRUM_BIN_COUNT - 1) as f64;
        SPECTRUM_MIN_HZ * (top_hz / SPECTRUM_MIN_HZ).powf(t)
    }
}

/// Амплитуда одного бина FFT в дБ с нормировкой `window_sum`.
fn magnitude_db(re: f32, im: f32, window_sum: f32) -> f32 {
    let magnitude = 2.0 * (re * re + im * im).sqrt() / window_sum;
    20.0 * (magnitude + 1e-9).log10()
}

/// Итеративный radix-2 FFT с бит-реверсной перестановкой, in-place.
/// `re.len() == im.len()` и степень двойки — контракт вызывающего.
fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    if n <= 1 {
        return;
    }
    debug_assert!(n.is_power_of_two(), "FFT требует степень двойки");

    // Бит-реверсная перестановка.
    let bits = n.trailing_zeros() - 1;
    for i in 0..n {
        let j = (i.reverse_bits() >> (usize::BITS - 1 - bits)) as usize;
        // Сравнение гарантирует однократный обмен.
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Бабочки по стадиям.
    let mut len = 2;
    while len <= n {
        let step = std::f64::consts::TAU / len as f64;
        let (wr, wi) = (step.cos() as f32, -(step.sin()) as f32);
        let half = len / 2;
        let mut base = 0;
        while base < n {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..half {
                let i0 = base + k;
                let i1 = i0 + half;
                let tr = re[i1] * cr - im[i1] * ci;
                let ti = re[i1] * ci + im[i1] * cr;
                re[i1] = re[i0] - tr;
                im[i1] = im[i0] - ti;
                re[i0] += tr;
                im[i0] += ti;
                let next_cr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next_cr;
            }
            base += len;
        }
        len *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn feed_sine(analyzer: &mut SpectrumAnalyzer, freq: f64, frames: usize) {
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let value = (std::f64::consts::TAU * freq * i as f64 / SR as f64).sin() as f32;
            samples.push(value);
            samples.push(value);
        }
        analyzer.push_interleaved(&samples);
    }

    fn compute_now(analyzer: &mut SpectrumAnalyzer) {
        // Два вызова с «прошедшим» интервалом: первый взводит last_compute,
        // второй реально считает.
        analyzer.compute_if_due(SR, Instant::now());
        let later = Instant::now() + COMPUTE_INTERVAL * 2;
        analyzer.compute_if_due(SR, later);
    }

    #[test]
    fn sine_peak_lands_on_its_frequency_bin() {
        let mut analyzer = SpectrumAnalyzer::new();
        feed_sine(&mut analyzer, 440.0, SPECTRUM_FFT_SIZE * 2);
        compute_now(&mut analyzer);
        let peak = analyzer
            .bins_db()
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        let peak_freq = analyzer.bin_freq(peak);
        // Соседние бины ~1.4% по частоте; допуск — три бина.
        assert!(
            (peak_freq - 440.0).abs() < 440.0 * 0.05,
            "пик {peak_freq} Гц не совпал с 440 Гц"
        );
    }

    #[test]
    fn full_scale_sine_reaches_near_zero_db() {
        // Полно шкальный синус даёт пик около 0 дБ. Лог-сетка бинов
        // (256 точек на 20 Гц..20 кГц) попадает между бинами FFT, а главный
        // лепесток окна Ханна занимает 4 бина — сеточный сэмпл тона даёт
        // до ~-4 дБ скалапинга (широкополосный сигнал это не замечает).
        let mut analyzer = SpectrumAnalyzer::new();
        feed_sine(&mut analyzer, 1500.0, SPECTRUM_FFT_SIZE * 4);
        compute_now(&mut analyzer);
        let max_db = analyzer.bins_db().iter().cloned().fold(f32::MIN, f32::max);
        assert!(
            (-4.5..=0.5).contains(&max_db),
            "полно шкальный синус дал {max_db} дБ вместо ~0"
        );
    }

    #[test]
    fn silence_stays_at_floor() {
        let mut analyzer = SpectrumAnalyzer::new();
        let samples = vec![0.0f32; SPECTRUM_FFT_SIZE * 4];
        analyzer.push_interleaved(&samples);
        compute_now(&mut analyzer);
        assert!(analyzer.bins_db().iter().all(|db| *db <= SPECTRUM_MIN_DB + 1.0));
    }

    #[test]
    fn empty_analyzer_is_floor() {
        let mut analyzer = SpectrumAnalyzer::new();
        compute_now(&mut analyzer);
        assert!(analyzer.bins_db().iter().all(|db| *db == SPECTRUM_MIN_DB));
    }

    #[test]
    fn throttling_skips_immediate_recompute() {
        let mut analyzer = SpectrumAnalyzer::new();
        feed_sine(&mut analyzer, 440.0, SPECTRUM_FFT_SIZE);
        let now = Instant::now();
        analyzer.compute_if_due(SR, now);
        // Сразу после расчёта повторный вызов в том же тике пропускается
        // (last_compute уже взведён) — ошибки/паники быть не должно.
        analyzer.compute_if_due(SR, now + Duration::from_millis(1));
        assert_eq!(analyzer.bins_db().len(), SPECTRUM_BIN_COUNT);
    }

    #[test]
    fn zero_sample_rate_is_noop() {
        let mut analyzer = SpectrumAnalyzer::new();
        feed_sine(&mut analyzer, 440.0, SPECTRUM_FFT_SIZE);
        analyzer.compute_if_due(0, Instant::now());
        assert_eq!(analyzer.sample_rate, 0);
        // Бины остаются на полу (расчёт не выполнялся).
        assert!(analyzer.bins_db().iter().all(|db| *db == SPECTRUM_MIN_DB));
    }

    #[test]
    fn odd_tail_is_ignored() {
        let mut analyzer = SpectrumAnalyzer::new();
        analyzer.push_interleaved(&[1.0, 1.0, 0.5]);
        // Нечётный хвост не должен паниковать; в буфере ровно один кадр.
        assert!(!analyzer.empty);
    }

    #[test]
    fn fft_matches_dft_for_small_size() {
        // Прямая проверка FFT против наивного DFT на 8 точках.
        let n = 8usize;
        let input: Vec<f32> = (0..n).map(|i| ((i * 7) % 11) as f32 / 11.0).collect();
        let mut re = input.clone();
        let mut im = vec![0.0f32; n];
        fft_in_place(&mut re, &mut im);
        for k in 0..n {
            let (mut dft_re, mut dft_im) = (0.0f32, 0.0f32);
            for (t, x) in input.iter().enumerate() {
                let angle = -std::f64::consts::TAU * k as f64 * t as f64 / n as f64;
                dft_re += x * angle.cos() as f32;
                dft_im += x * angle.sin() as f32;
            }
            assert!(
                (re[k] - dft_re).abs() < 1e-4 && (im[k] - dft_im).abs() < 1e-4,
                "бина {k}: FFT ({}, {}) != DFT ({dft_re}, {dft_im})",
                re[k],
                im[k]
            );
        }
    }
}

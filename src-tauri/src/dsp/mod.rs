//! DSP-пайплайн MMPlayer.
//!
//! Текущий тракт — честный Bypass: сигнал проходит без изменений.
//! Эта структура — точка подключения эквалайзера и эффектов в будущем:
//! `process_in_place` вызывается из cpal-колбэка, поэтому любые будущие
//! преобразования обязаны быть без аллокаций и блокировок.

/// DSP-пайплайн. Bypass-режим: прозрачный проход.
#[derive(Debug, Default, Clone, Copy)]
pub struct DspPipeline;

impl DspPipeline {
    /// Создаёт пайплайн в Bypass-режиме.
    pub fn new() -> Self {
        Self
    }

    /// Прозрачный проход (Bypass): сэмплы не изменяются.
    ///
    /// Вызывается из cpal-колбэка; сейчас сигнализатура идентичности —
    /// точка подключения EQ/эффектов.
    pub fn process_in_place(&self, buffer: &mut [f32]) {
        // Bypass: честный тракт без украшательств, сигнал не изменяется.
        let _ = buffer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bypass не изменяет сигнал: буфер на выходе байт-в-байт идентичен входу.
    #[test]
    fn bypass_is_identity() {
        let pipeline = DspPipeline::new();

        let mut buffer: Vec<f32> = (-32..32)
            .map(|i| (i as f32) / 33.0)
            .collect();
        let expected = buffer.clone();

        pipeline.process_in_place(&mut buffer);

        assert_eq!(buffer, expected);
    }

    /// Пустой и нечётный по длине буферы обрабатываются безопасно.
    #[test]
    fn handles_empty_and_odd_length_buffers() {
        let pipeline = DspPipeline::new();

        let mut empty: Vec<f32> = Vec::new();
        pipeline.process_in_place(&mut empty);
        assert!(empty.is_empty());

        let mut odd = vec![1.0, 2.0, 3.0];
        pipeline.process_in_place(&mut odd);
        assert_eq!(odd, vec![1.0, 2.0, 3.0]);
    }
}

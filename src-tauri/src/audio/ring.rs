//! Lock-free SPSC ring buffer для передачи декодированного f32 PCM
//! из decode-потока в cpal-колбэк.
//!
//! Инварианты:
//! * Один продюсер (`push_slice`) и один потребитель (`pop_slice`) — SPSC.
//! * Ёмкость — степень двойки (16384 сэмпла f32 = 8192 стерео-кадра).
//! * `head`/`tail` — монотонные `u64`, никогда не сравниваются по модулю:
//!   занятое пространство считается как `tail - head`, свободное — как
//!   `capacity - (tail - head)`.
//! * Порядок памяти: публикация записанных данных — `Release` на `tail`,
//!   чтение чужих публикаций — `Acquire`.
//! * `clear()` предназначен только для управляющего потока в момент,
//!   когда оба участника остановлены (например, после seek при остановленном
//!   воспроизведении).

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, Ordering};

/// Ёмкость буфера в сэмплах f32: 16384 = 8192 стерео-кадров (степень двойки).
pub const CAPACITY: usize = 16384;

/// Маска для перевода монотонного индекса в индекс внутри буфера.
const MASK: u64 = (CAPACITY - 1) as u64;

/// Атомарный счётчик, выровненный на отдельную cache-line (64 байта),
/// чтобы head и tail не делили кэш-линию между ядрами.
#[repr(align(64))]
struct CacheLinePadded(AtomicU64);

impl CacheLinePadded {
    const fn new(value: u64) -> Self {
        CacheLinePadded(AtomicU64::new(value))
    }

    fn load(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    fn store(&self, value: u64) {
        self.0.store(value, Ordering::Release)
    }

    fn fetch_add(&self, delta: u64) -> u64 {
        self.0.fetch_add(delta, Ordering::Release)
    }
}

/// SPSC ring buffer сэмплов f32.
pub struct SpscRing {
    buffer: UnsafeCell<Box<[f32]>>,
    /// Индекс следующего сэмпла для чтения (потребитель). Монотонный u64.
    head: CacheLinePadded,
    /// Индекс следующего сэмпла для записи (продюсер). Монотонный u64.
    tail: CacheLinePadded,
}

// SAFETY: доступ к `buffer` разрешён по контракту SPSC — запись выполняет
// только продюсер (до публикации `tail`), чтение — только потребитель
// (после Acquire-чтения `tail`). `head` пишет только потребитель.
unsafe impl Send for SpscRing {}
unsafe impl Sync for SpscRing {}

impl SpscRing {
    /// Создаёт буфер ёмкостью [`CAPACITY`] сэмплов.
    pub fn new() -> Self {
        let mut buffer = Vec::with_capacity(CAPACITY);
        buffer.resize(CAPACITY, 0.0);
        SpscRing {
            buffer: UnsafeCell::new(buffer.into_boxed_slice()),
            head: CacheLinePadded::new(0),
            tail: CacheLinePadded::new(0),
        }
    }

    /// Число сэмплов в буфере.
    pub fn len(&self) -> usize {
        usize::try_from(self.tail.load() - self.head.load()).unwrap_or(0)
    }

    /// `true`, если буфер пуст.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Сбрасывает содержимое буфера.
    ///
    /// Вызывать только из управляющего потока, когда продюсер и потребитель
    /// остановлены (иначе монотонность head/tail нарушится).
    pub fn clear(&self) {
        self.head.store(0);
        self.tail.store(0);
    }

    /// Записывает сэмплы из `source`. Возвращает число фактически
    /// записанных сэмплов (меньше `source.len()`, если буфер заполнен).
    pub fn push_slice(&self, source: &[f32]) -> usize {
        if source.is_empty() {
            return 0;
        }

        // SAFETY: см. инварианты на структуре — запись только продюсером.
        let buffer: &mut [f32] = unsafe { &mut *self.buffer.get() };
        let head = self.head.load();
        let tail = self.tail.load();
        let free = CAPACITY as u64 - (tail - head);
        let count = (source.len() as u64).min(free) as usize;
        if count == 0 {
            return 0;
        }

        // Две секции memcpy из-за заворота индекса по маске.
        let start = (tail & MASK) as usize;
        let first = count.min(CAPACITY - start);
        buffer[start..start + first].copy_from_slice(&source[..first]);
        if count > first {
            buffer[..count - first].copy_from_slice(&source[first..count]);
        }

        // Публикация записанных данных для потребителя.
        self.tail.fetch_add(count as u64);
        count
    }

    /// Читает сэмплы в `destination`. Возвращает число фактически
    /// прочитанных сэмплов; underrun (буфер пуст) — `0`.
    pub fn pop_slice(&self, destination: &mut [f32]) -> usize {
        if destination.is_empty() {
            return 0;
        }

        // SAFETY: см. инварианты на структуре — чтение только потребителем,
        // данные опубликованы Release-записью `tail` продюсера.
        let buffer: &[f32] = unsafe { &*self.buffer.get() };
        let tail = self.tail.load();
        let head = self.head.load();
        let available = (tail - head).min(destination.len() as u64) as usize;
        if available == 0 {
            return 0;
        }

        // Две секции memcpy из-за заворота индекса по маске.
        let start = (head & MASK) as usize;
        let first = available.min(CAPACITY - start);
        destination[..first].copy_from_slice(&buffer[start..start + first]);
        if available > first {
            destination[first..available].copy_from_slice(&buffer[..available - first]);
        }

        // Публикация освобождённого пространства для продюсера.
        self.head.fetch_add(available as u64);
        available
    }
}

impl Default for SpscRing {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Точная ёмкость: 16384 сэмпла помещаются целиком, ещё один — нет.
    #[test]
    fn exact_capacity_fill() {
        let ring = SpscRing::new();
        assert!(ring.is_empty());

        let full: Vec<f32> = (0..CAPACITY).map(|i| i as f32).collect();
        assert_eq!(ring.push_slice(&full), CAPACITY);
        assert_eq!(ring.len(), CAPACITY);
        assert_eq!(ring.push_slice(&[1.0]), 0);
        assert_eq!(ring.len(), CAPACITY);
    }

    /// Передача блоками: содержимое сохраняется по порядку.
    #[test]
    fn transfer_by_blocks_preserves_order() {
        let ring = SpscRing::new();
        let pushed: Vec<f32> = (0..5000).map(|i| i as f32).collect();
        assert_eq!(ring.push_slice(&pushed), 5000);

        let mut received = vec![0.0f32; 5000];
        let mut offset = 0;
        while offset < received.len() {
            let chunk_len = 512.min(received.len() - offset);
            let written = ring.pop_slice(&mut received[offset..offset + chunk_len]);
            assert_eq!(written, chunk_len);
            offset += written;
        }
        assert_eq!(received, pushed);
        assert!(ring.is_empty());
    }

    /// Передача по одному сэмплу.
    #[test]
    fn transfer_one_sample_at_a_time() {
        let ring = SpscRing::new();
        for i in 0..100 {
            assert_eq!(ring.push_slice(&[i as f32]), 1);
        }
        for i in 0..100 {
            let mut slot = [0.0f32; 1];
            assert_eq!(ring.pop_slice(&mut slot), 1);
            assert_eq!(slot[0], i as f32);
        }
        assert!(ring.is_empty());
    }

    /// Underrun: чтение из пустого буфера возвращает 0 и не паникует.
    #[test]
    fn pop_from_empty_returns_zero() {
        let ring = SpscRing::new();
        let mut slot = [0.0f32; 64];
        assert_eq!(ring.pop_slice(&mut slot), 0);
        assert_eq!(slot, [0.0f32; 64]);
    }

    /// Частичный underrun: запрошено больше, чем есть — отдаётся доступное.
    #[test]
    fn pop_returns_available_when_less_than_requested() {
        let ring = SpscRing::new();
        assert_eq!(ring.push_slice(&[1.0, 2.0, 3.0]), 3);
        let mut slot = [0.0f32; 8];
        assert_eq!(ring.pop_slice(&mut slot), 3);
        assert_eq!(&slot[..3], &[1.0, 2.0, 3.0]);
        assert!(ring.is_empty());
    }

    /// Wrap-around: указатели пересекают границу буфера многократно,
    /// монотонные u64 не переполняются, данные не искажаются.
    #[test]
    fn wrap_around_preserves_data() {
        let ring = SpscRing::new();
        let mut total_popped = 0;

        // Нулевой баланс раунда: за раунд записывается ровно 7000 сэмплов
        // (двумя срезами по ~3500) и читается ровно 7000 — буфер пуст между
        // раундами, а указатели каждый круг смещаются на 7000 и пересекают
        // границу ёмкости 16384 (28000 > 16384 за 4 раунда).
        for round in 0..4u64 {
            let block: Vec<f32> = (0..7000).map(|i| (round * 7000 + i) as f32).collect();

            let mut pushed = 0;
            while pushed < block.len() {
                let end = (pushed + 3500).min(block.len());
                let pushed_now = ring.push_slice(&block[pushed..end]);
                assert!(pushed_now > 0);
                pushed += pushed_now;
            }
            assert_eq!(pushed, 7000);

            let mut received = vec![0.0f32; 7000];
            let mut popped = 0;
            while popped < received.len() {
                let want = 3000.min(received.len() - popped);
                let popped_now = ring.pop_slice(&mut received[popped..popped + want]);
                assert!(popped_now > 0);
                popped += popped_now;
            }
            assert_eq!(received, block);
            total_popped += popped;
        }
        assert_eq!(total_popped, 28000);
        assert!(ring.is_empty());
    }

    /// Переполнение: push возвращает частичную запись.
    #[test]
    fn push_returns_partial_when_overflowing() {
        let ring = SpscRing::new();
        assert_eq!(ring.push_slice(&[1.0; 16000]), 16000);
        assert_eq!(ring.push_slice(&[2.0; 1000]), 384);
        assert_eq!(ring.len(), CAPACITY);

        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(ring.push_slice(&[3.0; 10]), 10);
    }
}

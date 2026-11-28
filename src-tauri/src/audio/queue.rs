//! Чистая state machine очереди плеера.
//!
//! Модуль не зависит от cpal/symphonia и не содержит аудио-специфики:
//! только `std` и тип `RepeatMode` из `audio/mod.rs` (единый источник типа).
//! Решения о запуске/остановке декодера принимает player (задача 3.3);
//! очередь хранит лишь состав, порядок и позицию.
//!
//! ## Представление порядка
//! Порядок воспроизведения хранится отдельным вектором `order`
//! (перестановка индексов `items`), чтобы:
//! * `set_shuffle(false)` восстанавливал естественный порядок без потери
//!   текущего трека;
//! * «сыгранная» часть (позиции `0..=pos` в `order`) не перемешивалась:
//!   `prev()` возвращает треки в том порядке, в каком они играли.
//!
//! ## Семантика epoch
//! `epoch` — монотонный счётчик (`u64`), отмечающий «новое прослушивание».
//! Bump происходит:
//! * при `set_queue` — новая сессия очереди (даже пустой);
//! * при любом возврате трека из `next`/`prev`/`advance_on_eos` — включая
//!   рестарт того же трека (repeat=One, `prev` с позицией > 3000 мс):
//!   это легитимное новое прослушивание, dedup play_events подавлять его
//!   не должен;
//! * при `note_seek()` — явный сигнал seek от player (3.3).
//! Методы, вернувшие `None` (конец очереди при repeat=Off), epoch
//! не меняют. Приращение — `wrapping_add`, чтобы никогда не паниковать;
//! переполнение `u64` за время жизни приложения недостижимо.
//!
//! ## Advance-on-EOS
//! Выбор формы: отдельный именованный метод `advance_on_eos()`, а не
//! переиспользование `next()` из player. Сегодня его семантика полностью
//! совпадает с `next()` (все режимы repeat), но player (3.3) вызывает его
//! из ветки «ring пуст + eos декодера»: путь авто-перехода зафиксирован
//! как отдельная точка входа и при необходимости сможет разойтись с ручным
//! `next()` без смены публичного контракта очереди.

use std::path::PathBuf;

use super::RepeatMode;

/// Элемент очереди: снимок трека, достаточный для запуска воспроизведения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    /// Идентификатор трека в БД (`tracks.id`).
    pub track_id: i64,
    /// Путь к файлу на диске.
    pub path: PathBuf,
    /// Длительность трека в миллисекундах (из БД).
    pub duration_ms: i64,
}

/// Детерминированный 64-битный LCG (константы Numerical Recipes) для shuffle.
///
/// Фиксированный seed: одинаковая несыгранная часть всегда даёт одну и ту же
/// перестановку — требование воспроизводимости тестов, а не криптостойкость.
/// Смещение по модулю для задач перемешивания плейлиста пренебрежимо.
struct Lcg {
    state: u64,
}

impl Lcg {
    /// Фиксированный seed, одинаковый для каждого вызова перемешивания.
    const SEED: u64 = 0x2545_F491_4F6C_DD1D;
    const MUL: u64 = 6364136223846793005;
    const ADD: u64 = 1442695040888963407;

    fn new() -> Self {
        Lcg { state: Self::SEED }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_mul(Self::MUL).wrapping_add(Self::ADD);
        self.state
    }

    /// Случайное значение в `0..bound`; при `bound == 0` возвращает 0.
    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }
}

/// Очередь воспроизведения плеера.
///
/// Все методы безопасны на пустой очереди: возвращают `Option` и не паникуют.
pub struct PlayerQueue {
    items: Vec<QueueItem>,
    /// Порядок воспроизведения — перестановка индексов `items`.
    order: Vec<usize>,
    /// Позиция текущего трека внутри `order`; `None` — активного трека нет
    /// (очередь пуста либо заполнена через `enqueue` без старта).
    pos: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    epoch: u64,
}

impl PlayerQueue {
    /// Порог рестарта текущего трека в `prev`, мс: позиция строго больше
    /// порога — рестарт, иначе переход к предыдущему.
    const RESTART_THRESHOLD_MS: i64 = 3000;

    pub fn new() -> Self {
        PlayerQueue {
            items: Vec::new(),
            order: Vec::new(),
            pos: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            epoch: 0,
        }
    }

    /// Заменяет очередь целиком и ставит активным трек с индексом
    /// `start_index`. Если `start_index` вне диапазона, он приводится
    /// к последнему элементу (проще и надёжнее, чем отказ: играть всё равно
    /// есть что). Вызовы с пустым `items` очищают очередь.
    /// Всегда bump'ает epoch — новая сессия прослушивания.
    /// Если shuffle уже включён, несыгранная часть перемешивается сразу.
    pub fn set_queue(&mut self, items: Vec<QueueItem>, start_index: usize) {
        self.bump();
        if items.is_empty() {
            self.items = Vec::new();
            self.order = Vec::new();
            self.pos = None;
            return;
        }
        let start = start_index.min(items.len() - 1);
        self.items = items;
        self.order = (0..self.items.len()).collect();
        self.pos = Some(start);
        if self.shuffle {
            self.shuffle_unplayed();
        }
    }

    /// Добавляет треки в конец очереди. Активный трек и позиция не меняются;
    /// при включённом shuffle новые треки попадают в несыгранную часть
    /// (после текущей позиции) и играют после уже перемешанного хвоста.
    /// `enqueue` в пустую очередь не запускает воспроизведение: активного
    /// трека нет, первый `next()` стартует с начала порядка.
    pub fn enqueue(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        let first_new = self.items.len();
        self.items.extend(items);
        self.order.extend(first_new..self.items.len());
    }

    /// Текущий трек, если он есть.
    pub fn current(&self) -> Option<&QueueItem> {
        let p = self.pos?;
        self.item_at(p)
    }

    /// Ручной переход к следующему треку.
    ///
    /// * repeat=One — рестарт текущего трека (bump epoch);
    /// * repeat=All — по концу порядка переход на начало (bump epoch);
    /// * repeat=Off — на последнем треке `None` без bump'а;
    /// * активного трека нет, но очередь не пуста — старт с первого
    ///   элемента порядка (bump epoch).
    pub fn next(&mut self) -> Option<QueueItem> {
        self.advance()
    }

    /// Авто-переход по EoS декодера; семантика идентична `next()` —
    /// см. док-комментарий модуля о выборе формы advance-on-EOS.
    pub fn advance_on_eos(&mut self) -> Option<QueueItem> {
        self.advance()
    }

    /// Переход к предыдущему треку с учётом позиции `position_ms` (мс).
    ///
    /// * позиция > 3000 мс — рестарт текущего трека (bump epoch);
    /// * позиция <= 3000 мс — переход к предыдущему в порядке воспроизведения;
    ///   на первом элементе: repeat=All — переход на последний (bump),
    ///   repeat=One — рестарт текущего (bump), repeat=Off — `None` без bump'а;
    /// * активного трека нет — `None`.
    pub fn prev(&mut self, position_ms: i64) -> Option<QueueItem> {
        if self.items.is_empty() {
            return None;
        }
        if position_ms > Self::RESTART_THRESHOLD_MS {
            return self.restart_current();
        }
        let p = self.pos?;
        if p > 0 {
            return self.jump_to(p - 1);
        }
        match self.repeat {
            RepeatMode::All => {
                let last = self.order.len().checked_sub(1)?;
                self.jump_to(last)
            }
            RepeatMode::One => self.restart_current(),
            RepeatMode::Off => None,
        }
    }

    /// Включает/выключает случайный порядок. Включение перемешивает только
    /// несыгранную часть (`order[pos+1..]`); сыгранная часть и текущий трек
    /// сохраняются. Выключение восстанавливает естественный порядок, сохраняя
    /// текущий трек. Само переключение epoch не меняет: активный трек прежний.
    pub fn set_shuffle(&mut self, shuffle: bool) {
        if self.shuffle == shuffle {
            return;
        }
        self.shuffle = shuffle;
        if shuffle {
            self.shuffle_unplayed();
        } else {
            let current_item = self.pos.map(|p| self.order[p]);
            self.order = (0..self.items.len()).collect();
            // В естественном порядке индекс item совпадает с позицией в order.
            self.pos = current_item;
        }
    }

    /// Меняет режим повтора. На epoch не влияет.
    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    /// Текущий режим повтора.
    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    /// Включён ли случайный порядок.
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Монотонный счётчик «новых прослушиваний» — см. док-комментарий модуля.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Явный сигнал seek от player (3.3): смена позиции внутри трека
    /// инвалидирует текущее прослушивание и bump'ает epoch.
    pub fn note_seek(&mut self) {
        self.bump();
    }

    // -- внутренние помощники ------------------------------------------------

    /// Трек на позиции `order_pos` порядка, если позиция валидна.
    fn item_at(&self, order_pos: usize) -> Option<&QueueItem> {
        let item_index = *self.order.get(order_pos)?;
        self.items.get(item_index)
    }

    /// Перейти на позицию `order_pos`, bump'нуть epoch и вернуть трек оттуда.
    fn jump_to(&mut self, order_pos: usize) -> Option<QueueItem> {
        let item = self.item_at(order_pos)?.clone();
        self.pos = Some(order_pos);
        self.bump();
        Some(item)
    }

    /// Рестарт текущего трека: то же самое прослушивание заново — bump epoch.
    fn restart_current(&mut self) -> Option<QueueItem> {
        let item = self.current()?.clone();
        self.bump();
        Some(item)
    }

    /// Общая логика `next` и `advance_on_eos`.
    fn advance(&mut self) -> Option<QueueItem> {
        if self.items.is_empty() {
            return None;
        }
        if self.repeat == RepeatMode::One {
            return self.restart_current();
        }
        let p = match self.pos {
            Some(p) => p,
            // Очередь не пуста, активного трека нет: старт с первого элемента.
            None => return self.jump_to(0),
        };
        if p + 1 < self.order.len() {
            return self.jump_to(p + 1);
        }
        match self.repeat {
            RepeatMode::All => self.jump_to(0),
            _ => None,
        }
    }

    /// Перемешивает несыгранную часть порядка (Fisher–Yates) детерминированным
    /// LCG с фиксированным seed. Сыгра́нная часть `order[0..=pos]` не меняется.
    fn shuffle_unplayed(&mut self) {
        let suffix_start = match self.pos {
            Some(p) => p + 1,
            None => 0,
        };
        if suffix_start >= self.order.len() {
            return;
        }
        let mut rng = Lcg::new();
        let suffix = &mut self.order[suffix_start..];
        for i in (1..suffix.len()).rev() {
            let j = rng.below(i + 1);
            suffix.swap(i, j);
        }
    }

    /// Инкремент epoch без паники при переполнении.
    fn bump(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }
}

impl Default for PlayerQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тестовая фабрика: track_id совпадает с номером, длительность 3 минуты.
    fn item(id: i64) -> QueueItem {
        QueueItem {
            track_id: id,
            path: PathBuf::from(format!("C:\\music\\track_{id}.flac")),
            duration_ms: 180_000,
        }
    }

    fn items(count: i64) -> Vec<QueueItem> {
        (0..count).map(item).collect()
    }

    fn queue(count: i64, start: usize) -> PlayerQueue {
        let mut q = PlayerQueue::new();
        q.set_queue(items(count), start);
        q
    }

    // -- next() во всех режимах повтора --------------------------------------

    #[test]
    fn next_repeat_off_stops_at_last() {
        let mut q = queue(3, 0);
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
        assert_eq!(q.next().map(|i| i.track_id), Some(2));
        assert_eq!(q.next(), None);
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn next_repeat_all_wraps_around() {
        let mut q = queue(3, 0);
        q.set_repeat(RepeatMode::All);
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
        assert_eq!(q.next().map(|i| i.track_id), Some(2));
        assert_eq!(q.next().map(|i| i.track_id), Some(0));
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
    }

    #[test]
    fn next_repeat_one_restarts_current() {
        let mut q = queue(3, 1);
        q.set_repeat(RepeatMode::One);
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
        assert_eq!(q.current().map(|i| i.track_id), Some(1));
    }

    // -- prev() с порогом 3000 мс --------------------------------------------

    #[test]
    fn prev_above_threshold_restarts_current() {
        let mut q = queue(3, 0);
        q.next();
        // 3001 мс > порога — рестарт текущего (id 1), а не переход к id 0.
        assert_eq!(q.prev(3001).map(|i| i.track_id), Some(1));
        assert_eq!(q.current().map(|i| i.track_id), Some(1));
    }

    #[test]
    fn prev_below_threshold_goes_to_previous() {
        let mut q = queue(3, 0);
        q.next();
        // 2999 мс <= порога — переход к предыдущему (id 0).
        assert_eq!(q.prev(2999).map(|i| i.track_id), Some(0));
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
    }

    #[test]
    fn prev_exactly_at_threshold_goes_to_previous() {
        let mut q = queue(3, 0);
        q.next();
        // Ровно 3000 мс НЕ рестартит: порог строгий (позиция > 3000).
        assert_eq!(q.prev(3000).map(|i| i.track_id), Some(0));
    }

    #[test]
    fn prev_at_first_off_returns_none() {
        let mut q = queue(3, 0);
        assert_eq!(q.prev(1000), None);
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
    }

    #[test]
    fn prev_at_first_all_wraps_to_last() {
        let mut q = queue(3, 0);
        q.set_repeat(RepeatMode::All);
        assert_eq!(q.prev(1000).map(|i| i.track_id), Some(2));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn prev_at_first_one_restarts_current() {
        let mut q = queue(3, 0);
        q.set_repeat(RepeatMode::One);
        assert_eq!(q.prev(1000).map(|i| i.track_id), Some(0));
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
    }

    #[test]
    fn prev_with_no_current_returns_none() {
        let mut q = PlayerQueue::new();
        q.enqueue(items(3));
        assert_eq!(q.current(), None);
        assert_eq!(q.prev(1000), None);
    }

    // -- shuffle ---------------------------------------------------------------

    #[test]
    fn shuffle_deterministic_same_sequence() {
        let build = || {
            let mut q = queue(8, 0);
            q.set_shuffle(true);
            q
        };
        let mut a = build();
        let mut b = build();
        // Полная последовательность воспроизведения: стартовый current
        // (играет сразу) + цепочка next() (сдвиги к следующему).
        let drain = |q: &mut PlayerQueue| -> Vec<i64> {
            let mut seq = Vec::new();
            if let Some(c) = q.current() {
                seq.push(c.track_id);
            }
            while let Some(i) = q.next() {
                seq.push(i.track_id);
            }
            seq
        };
        let seq_a = drain(&mut a);
        let seq_b = drain(&mut b);
        assert_eq!(seq_a, seq_b);
        // Перестановка — все треки присутствуют ровно по одному разу.
        let mut sorted_a = seq_a.clone();
        sorted_a.sort_unstable();
        assert_eq!(sorted_a, (0..8).collect::<Vec<i64>>());
    }

    #[test]
    fn shuffle_on_preserves_played_prefix_and_current() {
        let mut q = queue(6, 0);
        q.next();
        q.next(); // Стартовый 0 и next→1 сыграны; текущий — 2 (next() — сдвиг).
        q.set_shuffle(true);
        // Сыгранная часть ВКЛЮЧАЯ текущий не перемешана.
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
        assert_eq!(&q.order[0..=2], &[0, 1, 2]);
        // Несыгранная часть — перестановка оставшихся.
        let mut tail = q.order[3..].to_vec();
        tail.sort_unstable();
        assert_eq!(tail, vec![3, 4, 5]);
    }

    #[test]
    fn shuffle_off_restores_natural_order() {
        let mut q = queue(6, 0);
        q.set_shuffle(true);
        q.next(); // текущий — какой-то перемешанный трек из хвоста
        let shuffled_current = q.current().unwrap().track_id;
        q.set_shuffle(false);
        assert_eq!(q.order, (0..6).collect::<Vec<usize>>());
        assert_eq!(q.current().map(|i| i.track_id), Some(shuffled_current));
        // Естественный преемник текущего трека.
        assert_eq!(q.next().map(|i| i.track_id), Some(shuffled_current + 1));
    }

    #[test]
    fn shuffle_off_restores_current_at_natural_position() {
        let mut q = queue(5, 3);
        q.set_shuffle(true);
        q.set_shuffle(false);
        // Текущий трек сохранён, позиция — его естественный индекс.
        assert_eq!(q.current().map(|i| i.track_id), Some(3));
        assert_eq!(q.pos, Some(3));
    }

    #[test]
    fn set_shuffle_does_not_bump_epoch() {
        let mut q = queue(3, 0);
        let before = q.epoch();
        q.set_shuffle(true);
        q.set_shuffle(false);
        assert_eq!(q.epoch(), before);
    }

    // -- advance_on_eos (авто-переход) ---------------------------------------

    #[test]
    fn advance_on_eos_repeat_off_stops_at_last() {
        let mut q = queue(3, 0);
        q.next();
        q.next();
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
        assert_eq!(q.advance_on_eos(), None);
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn advance_on_eos_repeat_all_wraps() {
        let mut q = queue(3, 0);
        q.set_repeat(RepeatMode::All);
        q.next();
        q.next(); // на последнем
        assert_eq!(q.advance_on_eos().map(|i| i.track_id), Some(0));
    }

    #[test]
    fn advance_on_eos_repeat_one_restarts() {
        let mut q = queue(3, 1);
        q.set_repeat(RepeatMode::One);
        assert_eq!(q.advance_on_eos().map(|i| i.track_id), Some(1));
        assert_eq!(q.advance_on_eos().map(|i| i.track_id), Some(1));
    }

    #[test]
    fn advance_on_eos_matches_next_from_mid_queue() {
        let mut a = queue(4, 0);
        let mut b = queue(4, 0);
        a.next();
        b.next();
        assert_eq!(
            a.advance_on_eos().map(|i| i.track_id),
            b.next().map(|i| i.track_id)
        );
    }

    // -- пустая и одноэлементная очереди --------------------------------------

    #[test]
    fn empty_queue_all_methods_safe() {
        let mut q = PlayerQueue::new();
        assert_eq!(q.current(), None);
        assert_eq!(q.next(), None);
        assert_eq!(q.prev(1000), None);
        assert_eq!(q.advance_on_eos(), None);
        q.enqueue(Vec::new());
        q.set_shuffle(true);
        q.set_shuffle(false);
        q.set_repeat(RepeatMode::All);
        assert_eq!(q.repeat(), RepeatMode::All);
        assert_eq!(q.shuffle(), false);
        q.set_queue(Vec::new(), 0);
        assert_eq!(q.current(), None);
        assert_eq!(q.next(), None);
    }

    #[test]
    fn single_item_repeat_off() {
        let mut q = queue(1, 0);
        assert_eq!(q.next(), None);
        assert_eq!(q.prev(1000), None);
        // Рестарт по позиции > порога работает и на одиночном треке.
        assert_eq!(q.prev(5000).map(|i| i.track_id), Some(0));
    }

    #[test]
    fn single_item_repeat_all_wraps_to_same() {
        let mut q = queue(1, 0);
        q.set_repeat(RepeatMode::All);
        assert_eq!(q.next().map(|i| i.track_id), Some(0));
        assert_eq!(q.prev(1000).map(|i| i.track_id), Some(0));
    }

    #[test]
    fn single_item_repeat_one_restarts() {
        let mut q = queue(1, 0);
        q.set_repeat(RepeatMode::One);
        assert_eq!(q.next().map(|i| i.track_id), Some(0));
        assert_eq!(q.advance_on_eos().map(|i| i.track_id), Some(0));
        assert_eq!(q.prev(1000).map(|i| i.track_id), Some(0));
    }

    // -- enqueue --------------------------------------------------------------

    #[test]
    fn enqueue_appends_to_end_of_queue() {
        let mut q = queue(2, 0);
        q.enqueue(vec![item(2), item(3)]);
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
        assert_eq!(q.next().map(|i| i.track_id), Some(2));
        assert_eq!(q.next().map(|i| i.track_id), Some(3));
        // repeat=Off — на новом конце очереди остановка.
        assert_eq!(q.next(), None);
    }

    #[test]
    fn enqueue_into_empty_queue_then_next_starts_first() {
        let mut q = PlayerQueue::new();
        q.enqueue(items(3));
        assert_eq!(q.current(), None);
        assert_eq!(q.next().map(|i| i.track_id), Some(0));
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
    }

    // -- epoch ----------------------------------------------------------------

    #[test]
    fn epoch_bumps_on_track_change() {
        let mut q = queue(3, 0);
        let before = q.epoch();
        q.next();
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_bumps_on_set_queue() {
        let mut q = PlayerQueue::new();
        let before = q.epoch();
        q.set_queue(items(3), 0);
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_bumps_on_seek() {
        let mut q = queue(3, 0);
        let before = q.epoch();
        q.note_seek();
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_bumps_on_repeat_one_restart() {
        let mut q = queue(3, 0);
        q.set_repeat(RepeatMode::One);
        let before = q.epoch();
        // Рестарт того же трека — легитимное новое прослушивание.
        q.next();
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_bumps_on_prev_restart_of_same_track() {
        let mut q = queue(3, 0);
        q.next();
        let before = q.epoch();
        q.prev(5000); // рестарт текущего
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_bumps_on_advance_on_eos() {
        let mut q = queue(3, 0);
        let before = q.epoch();
        q.advance_on_eos();
        assert_eq!(q.epoch(), before + 1);
    }

    #[test]
    fn epoch_not_bumped_when_none_returned() {
        let mut q = queue(3, 0);
        q.next();
        q.next(); // последний, repeat=Off
        let before = q.epoch();
        assert_eq!(q.next(), None);
        assert_eq!(q.epoch(), before);

        let mut first = queue(3, 0);
        let before_first = first.epoch();
        assert_eq!(first.prev(1000), None);
        assert_eq!(first.epoch(), before_first);
    }

    #[test]
    fn epoch_is_monotonic_across_operations() {
        let mut q = queue(3, 0);
        let mut last = q.epoch();
        for _ in 0..50 {
            q.next();
            q.note_seek();
            let current = q.epoch();
            assert!(current > last);
            last = current;
        }
    }

    // -- прочее ---------------------------------------------------------------

    #[test]
    fn set_queue_clamps_out_of_range_start_index() {
        let mut q = PlayerQueue::new();
        q.set_queue(items(3), 100);
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn set_queue_empty_clears_current() {
        let mut q = queue(3, 0);
        q.set_queue(Vec::new(), 0);
        assert_eq!(q.current(), None);
        assert_eq!(q.next(), None);
    }

    #[test]
    fn set_queue_applies_shuffle_immediately() {
        let mut q = PlayerQueue::new();
        q.set_shuffle(true);
        q.set_queue(items(6), 0);
        // Текущий — стартовый элемент, сыгранная часть = [0].
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
        assert_eq!(q.order[0], 0);
        // Несыгранная часть перемешана: это перестановка 1..6.
        let mut tail = q.order[1..].to_vec();
        tail.sort_unstable();
        assert_eq!(tail, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn getters_reflect_state() {
        let mut q = queue(3, 0);
        assert_eq!(q.repeat(), RepeatMode::Off);
        assert_eq!(q.shuffle(), false);
        q.set_repeat(RepeatMode::One);
        q.set_shuffle(true);
        assert_eq!(q.repeat(), RepeatMode::One);
        assert_eq!(q.shuffle(), true);
    }
}

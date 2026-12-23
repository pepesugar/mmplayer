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
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::RepeatMode;

/// Элемент очереди: снимок трека, достаточный для запуска воспроизведения.
///
/// RG-поля (гейны ReplayGain в дБ, `None` — нет данных в БД) заполняются при
/// резолве треков и используются worker-потоком для подготовки гейна трека
/// ДО кроссфейд-микширования (у треков в кроссфейде разные гейны).
#[derive(Clone, Debug, PartialEq)]
pub struct QueueItem {
    /// Идентификатор трека в БД (`tracks.id`).
    pub track_id: i64,
    /// Путь к файлу на диске.
    pub path: PathBuf,
    /// Длительность трека в миллисекундах (из БД).
    pub duration_ms: i64,
    /// Гейн ReplayGain по треку, дБ (`None` — не задан).
    pub rg_track_gain_db: Option<f64>,
    /// Гейн ReplayGain по альбому, дБ (`None` — не задан).
    pub rg_album_gain_db: Option<f64>,
}

/// Сериализуемый снимок очереди воспроизведения для IPC (`get_queue`,
/// событие `queue-changed`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    /// Идентификаторы треков в текущем порядке воспроизведения (с учётом shuffle).
    pub track_ids: Vec<i64>,
    /// Позиция активного трека внутри `track_ids` (`None` — нет активного трека).
    pub current_index: Option<usize>,
    /// Включён ли случайный порядок.
    pub shuffle: bool,
    /// Режим повтора.
    pub repeat: RepeatMode,
    /// Монотонный счётчик ревизий очереди для синхронизации UI.
    pub revision: u64,
}

impl QueueSnapshot {
    pub fn initial() -> Self {
        Self {
            track_ids: Vec::new(),
            current_index: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            revision: 0,
        }
    }
}

/// Результат удаления элемента очереди по позиции в порядке воспроизведения.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoveOutcome {
    /// Индекс вне диапазона — очередь не изменилась.
    OutOfBounds,
    /// Удалён неактивный трек — текущий трек продолжает играть.
    Removed,
    /// Удалён активный трек: `Some(item)` — следующий трек, `None` — стоп.
    CurrentRemoved(Option<QueueItem>),
}

/// Счётчик соли для энтропийного seed, чтобы последовательные экземпляры
/// в пределах одной наносекунды получали разные последовательности.
static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// 64-битный LCG (константы Numerical Recipes) для перемешивания очереди.
///
/// В продакшн-конструкторе ([`Lcg::from_entropy`]) инициализируется от
/// системного времени и атомарного счётчика; в тестах доступен
/// детерминированный [`Lcg::with_seed`].
struct Lcg {
    state: u64,
}

impl Lcg {
    /// Фиксированный seed по умолчанию для воспроизводимых тестов.
    #[cfg(test)]
    const DEFAULT_TEST_SEED: u64 = 0x2545_F491_4F6C_DD1D;
    const MUL: u64 = 6364136223846793005;
    const ADD: u64 = 1442695040888963407;

    fn with_seed(seed: u64) -> Self {
        Lcg { state: seed }
    }

    fn from_entropy() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let salt = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed);
        // SplitMix64-миксер: хорошо перемешивает близкие значения времени и соли.
        let mut z = nanos.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Lcg { state: z }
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
    revision: u64,
    rng: Lcg,
}

impl PlayerQueue {
    /// Порог рестарта текущего трека в `prev`, мс: позиция строго больше
    /// порога — рестарт, иначе переход к предыдущему.
    const RESTART_THRESHOLD_MS: i64 = 3000;

    /// Создаёт очередь с энтропийным генератором для перемешивания.
    pub fn new() -> Self {
        Self::with_rng(Lcg::from_entropy())
    }

    /// Создаёт очередь с фиксированным seed (для воспроизводимых тестов).
    pub fn with_seed(seed: u64) -> Self {
        Self::with_rng(Lcg::with_seed(seed))
    }

    fn with_rng(rng: Lcg) -> Self {
        PlayerQueue {
            items: Vec::new(),
            order: Vec::new(),
            pos: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            epoch: 0,
            revision: 0,
            rng,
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
        self.bump_revision();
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

    /// Заменяет очередь целиком, включает `shuffle = true` и перемешивает
    /// ВСЕ элементы (включая стартовый трек `order[0]`).
    /// Предназначено для «перемешки библиотеки» и запуска плейлиста вперемешку.
    pub fn set_queue_shuffled(&mut self, items: Vec<QueueItem>) {
        self.bump();
        self.bump_revision();
        self.shuffle = true;
        if items.is_empty() {
            self.items = Vec::new();
            self.order = Vec::new();
            self.pos = None;
            return;
        }
        self.items = items;
        self.order = (0..self.items.len()).collect();
        self.shuffle_slice(0);
        self.pos = Some(0);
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
        self.bump_revision();
    }

    /// Вставляет треки сразу после активного трека («Воспроизвести следующим»).
    /// Если активного трека нет (`pos == None`), вставляет в начало порядка.
    /// Активный трек, позиция и `epoch` не меняются.
    pub fn enqueue_next(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        let first_new = self.items.len();
        self.items.extend(items);
        let insert_at = match self.pos {
            Some(p) => (p + 1).min(self.order.len()),
            None => 0,
        };
        self.order.splice(insert_at..insert_at, first_new..self.items.len());
        self.bump_revision();
    }

    /// Переход к треку по его позиции в текущем порядке воспроизведения (`order`).
    /// Если индекс вне диапазона — `None` без изменения состояния.
    pub fn jump_to_index(&mut self, order_pos: usize) -> Option<QueueItem> {
        self.jump_to(order_pos)
    }

    /// Перезапускает текущий трек (если `pos` установлен) или стартует с первого
    /// трека очереди (если `pos == None`, но очередь не пуста). Всегда bump'ает
    /// `epoch`, т.к. начинает новое прослушивание после остановки/конца очереди.
    pub fn restart_or_start(&mut self) -> Option<QueueItem> {
        if self.items.is_empty() {
            return None;
        }
        if self.pos.is_some() {
            self.restart_current()
        } else {
            self.jump_to(0)
        }
    }

    /// Удаляет трек на позиции `order_pos` в текущем порядке воспроизведения.
    /// Сохраняет инвариант: `order` всегда остаётся перестановкой `0..items.len()`.
    pub fn remove_at(&mut self, order_pos: usize) -> RemoveOutcome {
        if order_pos >= self.order.len() {
            return RemoveOutcome::OutOfBounds;
        }
        let removed_item_idx = self.order.remove(order_pos);
        self.items.remove(removed_item_idx);
        for idx in &mut self.order {
            if *idx > removed_item_idx {
                *idx -= 1;
            }
        }
        self.bump_revision();

        match self.pos {
            None => RemoveOutcome::Removed,
            Some(p) if order_pos < p => {
                self.pos = Some(p - 1);
                RemoveOutcome::Removed
            }
            Some(p) if order_pos > p => RemoveOutcome::Removed,
            Some(p) => {
                self.bump();
                if self.order.is_empty() {
                    self.pos = None;
                    return RemoveOutcome::CurrentRemoved(None);
                }
                if p < self.order.len() {
                    self.pos = Some(p);
                    return RemoveOutcome::CurrentRemoved(self.current().cloned());
                }
                // Удалён последний элемент порядка.
                if self.repeat == RepeatMode::All {
                    self.pos = Some(0);
                    RemoveOutcome::CurrentRemoved(self.current().cloned())
                } else {
                    self.pos = None;
                    RemoveOutcome::CurrentRemoved(None)
                }
            }
        }
    }

    /// Перемещает элемент с позиции `from_pos` на позицию `to_pos` в текущем
    /// порядке воспроизведения. Возвращает `false`, если индекс вне диапазона.
    /// Активный трек не прерывается (`epoch` не меняется), `pos` корректируется.
    pub fn move_item(&mut self, from_pos: usize, to_pos: usize) -> bool {
        if from_pos >= self.order.len() || to_pos >= self.order.len() {
            return false;
        }
        if from_pos == to_pos {
            return true;
        }
        let item_idx = self.order.remove(from_pos);
        self.order.insert(to_pos, item_idx);
        if let Some(p) = self.pos {
            self.pos = Some(if p == from_pos {
                to_pos
            } else if from_pos < p && p <= to_pos {
                p - 1
            } else if to_pos <= p && p < from_pos {
                p + 1
            } else {
                p
            });
        }
        self.bump_revision();
        true
    }

    /// Полностью очищает очередь и сбрасывает активный трек.
    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.pos = None;
        self.bump();
        self.bump_revision();
    }

    /// Количество треков в очереди.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Пуста ли очередь.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Позиция активного трека в текущем порядке воспроизведения.
    pub fn position(&self) -> Option<usize> {
        self.pos
    }

    /// Идентификаторы треков в текущем порядке воспроизведения.
    pub fn ordered_track_ids(&self) -> Vec<i64> {
        self.order
            .iter()
            .filter_map(|&idx| self.items.get(idx).map(|item| item.track_id))
            .collect()
    }

    /// Снимок состояния очереди для IPC и событий.
    pub fn snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            track_ids: self.ordered_track_ids(),
            current_index: self.pos,
            shuffle: self.shuffle,
            repeat: self.repeat,
            revision: self.revision,
        }
    }

    /// Монотонный счётчик ревизий очереди.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Текущий трек, если он есть.
    pub fn current(&self) -> Option<&QueueItem> {
        let p = self.pos?;
        self.item_at(p)
    }

    /// Следующий трек в очереди без изменения состояния (`pos`, `epoch`, `revision`).
    ///
    /// Семантика полностью совпадает с [`Self::advance_on_eos`] / [`Self::next`]:
    /// используется для фоновой предзагрузки следующего трека.
    pub fn peek_next(&self) -> Option<&QueueItem> {
        if self.items.is_empty() {
            return None;
        }
        if self.repeat == RepeatMode::One {
            return self.current();
        }
        let p = match self.pos {
            Some(p) => p,
            None => return self.item_at(0),
        };
        if p + 1 < self.order.len() {
            return self.item_at(p + 1);
        }
        match self.repeat {
            RepeatMode::All => self.item_at(0),
            _ => None,
        }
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
        self.bump_revision();
    }

    /// Меняет режим повтора. На epoch не влияет.
    pub fn set_repeat(&mut self, mode: RepeatMode) {
        if self.repeat == mode {
            return;
        }
        self.repeat = mode;
        self.bump_revision();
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

    /// Перейти на позицию `order_pos`, bump'нуть epoch и revision и вернуть трек оттуда.
    fn jump_to(&mut self, order_pos: usize) -> Option<QueueItem> {
        let item = self.item_at(order_pos)?.clone();
        self.pos = Some(order_pos);
        self.bump();
        self.bump_revision();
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

    /// Перемешивает несыгранную часть порядка (`order[pos+1..]`), сохраняя
    /// сыгранную часть `order[0..=pos]` неизменной.
    fn shuffle_unplayed(&mut self) {
        let suffix_start = match self.pos {
            Some(p) => p + 1,
            None => 0,
        };
        self.shuffle_slice(suffix_start);
    }

    /// Перемешивает срез `order[start..]` алгоритмом Fisher–Yates.
    fn shuffle_slice(&mut self, start: usize) {
        if start >= self.order.len() {
            return;
        }
        let suffix = &mut self.order[start..];
        for i in (1..suffix.len()).rev() {
            let j = self.rng.below(i + 1);
            suffix.swap(i, j);
        }
    }

    /// Инкремент epoch без паники при переполнении.
    fn bump(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Инкремент ревизии очереди без паники при переполнении.
    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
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
            rg_track_gain_db: None,
            rg_album_gain_db: None,
        }
    }

    fn items(count: i64) -> Vec<QueueItem> {
        (0..count).map(item).collect()
    }

    fn queue(count: i64, start: usize) -> PlayerQueue {
        let mut q = PlayerQueue::with_seed(Lcg::DEFAULT_TEST_SEED);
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

    // -- set_queue_shuffled --------------------------------------------------

    #[test]
    fn set_queue_shuffled_permutes_all_including_first() {
        let mut q = PlayerQueue::with_seed(42);
        q.set_queue_shuffled(items(20));
        assert!(q.shuffle());
        assert_eq!(q.position(), Some(0));
        assert_eq!(q.len(), 20);
        let ids = q.ordered_track_ids();
        assert_eq!(ids.len(), 20);
        // Полная перестановка 0..20.
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<i64>>());
        // Вероятность совпадения с естественным порядком 1/20! — не равна ему.
        assert_ne!(ids, (0..20).collect::<Vec<i64>>());
        // Выключение shuffle восстанавливает естественный порядок с сохранением текущего трека.
        let current_id = q.current().unwrap().track_id;
        q.set_shuffle(false);
        assert_eq!(q.ordered_track_ids(), (0..20).collect::<Vec<i64>>());
        assert_eq!(q.current().map(|i| i.track_id), Some(current_id));
        assert_eq!(q.position(), Some(current_id as usize));
    }

    #[test]
    fn set_queue_shuffled_empty_clears_queue() {
        let mut q = queue(3, 0);
        q.set_queue_shuffled(Vec::new());
        assert!(q.is_empty());
        assert!(q.shuffle());
        assert_eq!(q.position(), None);
        assert_eq!(q.current(), None);
    }

    #[test]
    fn entropy_seeded_queues_produce_distinct_shuffles() {
        let mut q1 = PlayerQueue::new();
        let mut q2 = PlayerQueue::new();
        q1.set_queue_shuffled(items(30));
        q2.set_queue_shuffled(items(30));
        assert_ne!(q1.ordered_track_ids(), q2.ordered_track_ids());
    }

    #[test]
    fn repeated_set_queue_shuffled_varies_first_track() {
        let mut q = PlayerQueue::with_seed(12345);
        let mut first_tracks = std::collections::HashSet::new();
        for _ in 0..10 {
            q.set_queue_shuffled(items(20));
            first_tracks.insert(q.current().unwrap().track_id);
        }
        assert!(
            first_tracks.len() > 1,
            "первый трек должен меняться при повторном перемешивании, получено: {first_tracks:?}"
        );
    }

    // -- enqueue_next --------------------------------------------------------

    #[test]
    fn enqueue_next_inserts_immediately_after_current() {
        let mut q = queue(3, 0); // [0, 1, 2], current = 0
        let epoch_before = q.epoch();
        let rev_before = q.revision();
        q.enqueue_next(vec![item(10), item(11)]);
        assert_eq!(q.epoch(), epoch_before);
        assert!(q.revision() > rev_before);
        assert_eq!(q.ordered_track_ids(), vec![0, 10, 11, 1, 2]);
        assert_eq!(q.current().map(|i| i.track_id), Some(0));
        assert_eq!(q.next().map(|i| i.track_id), Some(10));
        assert_eq!(q.next().map(|i| i.track_id), Some(11));
        assert_eq!(q.next().map(|i| i.track_id), Some(1));
    }

    #[test]
    fn enqueue_next_on_empty_queue_prepends_without_starting() {
        let mut q = PlayerQueue::new();
        q.enqueue(vec![item(1)]);
        q.enqueue_next(vec![item(2), item(3)]);
        assert_eq!(q.current(), None);
        assert_eq!(q.ordered_track_ids(), vec![2, 3, 1]);
        assert_eq!(q.next().map(|i| i.track_id), Some(2));
    }

    // -- jump_to_index -------------------------------------------------------

    #[test]
    fn jump_to_index_moves_position_and_bumps_epoch() {
        let mut q = queue(4, 0);
        let epoch_before = q.epoch();
        let jumped = q.jump_to_index(2);
        assert_eq!(jumped.map(|i| i.track_id), Some(2));
        assert_eq!(q.position(), Some(2));
        assert_eq!(q.epoch(), epoch_before + 1);
        // Вне диапазона — None, состояние не меняется.
        assert_eq!(q.jump_to_index(99), None);
        assert_eq!(q.position(), Some(2));
        assert_eq!(q.epoch(), epoch_before + 1);
    }

    // -- remove_at -----------------------------------------------------------

    #[test]
    fn remove_at_before_and_after_current_keeps_active_track() {
        let mut q = queue(4, 2); // [0, 1, 2, 3], current = 2 (pos 2)
        let epoch_before = q.epoch();
        assert_eq!(q.remove_at(0), RemoveOutcome::Removed);
        assert_eq!(q.ordered_track_ids(), vec![1, 2, 3]);
        assert_eq!(q.position(), Some(1));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
        assert_eq!(q.epoch(), epoch_before);

        assert_eq!(q.remove_at(2), RemoveOutcome::Removed);
        assert_eq!(q.ordered_track_ids(), vec![1, 2]);
        assert_eq!(q.position(), Some(1));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));
        assert_eq!(q.remove_at(10), RemoveOutcome::OutOfBounds);
    }

    #[test]
    fn remove_at_current_advances_or_stops_by_repeat_mode() {
        // Середина очереди → переход к следующему.
        let mut q = queue(3, 1); // [0, 1, 2], current = 1
        assert_eq!(q.remove_at(1), RemoveOutcome::CurrentRemoved(Some(item(2))));
        assert_eq!(q.ordered_track_ids(), vec![0, 2]);
        assert_eq!(q.position(), Some(1));

        // Конец очереди, repeat=Off → CurrentRemoved(None), pos=None.
        assert_eq!(q.remove_at(1), RemoveOutcome::CurrentRemoved(None));
        assert_eq!(q.ordered_track_ids(), vec![0]);
        assert_eq!(q.position(), None);

        // Конец очереди, repeat=All → wrap на начало.
        let mut q_all = queue(2, 1);
        q_all.set_repeat(RepeatMode::All);
        assert_eq!(q_all.remove_at(1), RemoveOutcome::CurrentRemoved(Some(item(0))));
        assert_eq!(q_all.position(), Some(0));
    }

    #[test]
    fn remove_at_preserves_order_permutation_invariant_under_shuffle() {
        let mut q = PlayerQueue::with_seed(7);
        q.set_queue_shuffled(items(6));
        let expected_after: Vec<i64> = {
            let mut ids = q.ordered_track_ids();
            ids.remove(2);
            ids
        };
        assert_eq!(q.remove_at(2), RemoveOutcome::Removed);
        assert_eq!(q.ordered_track_ids(), expected_after);
        // Выключение shuffle не должно паниковать и должно сохранить все оставшиеся треки.
        let cur = q.current().unwrap().track_id;
        q.set_shuffle(false);
        assert_eq!(q.current().map(|i| i.track_id), Some(cur));
        assert_eq!(q.len(), 5);
    }

    // -- move_item -----------------------------------------------------------

    #[test]
    fn move_item_reorders_and_tracks_current_position() {
        let mut q = queue(5, 2); // [0, 1, 2, 3, 4], current = 2 (pos 2)
        let epoch_before = q.epoch();

        // Перемещаем элемент до текущего -> после текущего: pos сдвигается влево.
        assert!(q.move_item(0, 4));
        assert_eq!(q.ordered_track_ids(), vec![1, 2, 3, 4, 0]);
        assert_eq!(q.position(), Some(1));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));

        // Перемещаем элемент после текущего -> до текущего: pos сдвигается вправо.
        assert!(q.move_item(3, 0));
        assert_eq!(q.ordered_track_ids(), vec![4, 1, 2, 3, 0]);
        assert_eq!(q.position(), Some(2));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));

        // Перемещаем сам текущий трек: pos следует за ним.
        assert!(q.move_item(2, 4));
        assert_eq!(q.ordered_track_ids(), vec![4, 1, 3, 0, 2]);
        assert_eq!(q.position(), Some(4));
        assert_eq!(q.current().map(|i| i.track_id), Some(2));

        assert_eq!(q.epoch(), epoch_before);
        assert!(!q.move_item(0, 99));
        assert!(!q.move_item(99, 0));
    }

    // -- clear & snapshot ----------------------------------------------------

    #[test]
    fn clear_empties_queue_and_snapshot_serializes_camel_case() {
        let mut q = queue(3, 1);
        let snap = q.snapshot();
        assert_eq!(snap.track_ids, vec![0, 1, 2]);
        assert_eq!(snap.current_index, Some(1));
        assert!(!snap.shuffle);
        assert_eq!(snap.repeat, RepeatMode::Off);
        assert!(snap.revision > 0);

        let json = serde_json::to_value(&snap).expect("сериализация QueueSnapshot");
        assert!(json.get("trackIds").is_some());
        assert!(json.get("currentIndex").is_some());
        assert!(json.get("shuffle").is_some());
        assert!(json.get("repeat").is_some());
        assert!(json.get("revision").is_some());

        let rev_before = q.revision();
        let epoch_before = q.epoch();
        q.clear();
        assert!(q.is_empty());
        assert_eq!(q.position(), None);
        assert_eq!(q.current(), None);
        assert_eq!(q.epoch(), epoch_before + 1);
        assert!(q.revision() > rev_before);
    }

    // -- peek_next -----------------------------------------------------------

    #[test]
    fn peek_next_matches_advance_in_all_repeat_modes_without_mutation() {
        // RepeatMode::Off
        let mut q = queue(3, 0);
        let epoch_before = q.epoch();
        let rev_before = q.revision();
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(1));
        assert_eq!(q.position(), Some(0));
        assert_eq!(q.epoch(), epoch_before);
        assert_eq!(q.revision(), rev_before);

        q.next(); // pos = 1
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(2));
        q.next(); // pos = 2 (последний)
        assert_eq!(q.peek_next(), None);

        // RepeatMode::All на последнем треке заворачивает на начало
        q.set_repeat(RepeatMode::All);
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(0));

        // RepeatMode::One всегда указывает на текущий трек
        q.set_repeat(RepeatMode::One);
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn peek_next_handles_empty_unstarted_and_queue_mutations() {
        let mut q = PlayerQueue::with_seed(Lcg::DEFAULT_TEST_SEED);
        assert_eq!(q.peek_next(), None);

        // Очередь заполнена без активного трека (pos == None) -> первый трек.
        q.enqueue(items(3));
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(0));

        // Старт с 0, затем enqueue_next меняет следующий трек.
        q.set_queue(items(3), 0);
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(1));
        q.enqueue_next(vec![item(99)]);
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(99));

        // Удаление следующего трека возвращает прежний.
        assert_eq!(q.remove_at(1), RemoveOutcome::Removed);
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(1));

        // Перемещение трека на позицию сразу после текущего.
        assert!(q.move_item(2, 1));
        assert_eq!(q.peek_next().map(|i| i.track_id), Some(2));
    }

    #[test]
    fn restart_or_start_restarts_current_or_starts_from_zero() {
        let mut q = PlayerQueue::with_seed(Lcg::DEFAULT_TEST_SEED);
        assert_eq!(q.restart_or_start(), None);

        // Очередь с pos == None стартует с первого трека.
        q.enqueue(items(3));
        let epoch0 = q.epoch();
        let started = q.restart_or_start().expect("должен стартовать первый трек");
        assert_eq!(started.track_id, 0);
        assert_eq!(q.position(), Some(0));
        assert_eq!(q.epoch(), epoch0 + 1);

        // На последнем треке restart_or_start перезапускает именно его с бампом epoch.
        q.next();
        q.next();
        assert_eq!(q.position(), Some(2));
        let epoch_last = q.epoch();
        let restarted = q.restart_or_start().expect("должен перезапустить текущий трек");
        assert_eq!(restarted.track_id, 2);
        assert_eq!(q.position(), Some(2));
        assert_eq!(q.epoch(), epoch_last + 1);
    }
}

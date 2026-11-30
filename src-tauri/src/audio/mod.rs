//! Аудио-ядро MMPlayer: lock-free ring buffer, декодер symphonia, ресемплер rubato,
//! player-ядро (cpal + очередь + позиция).

use serde::{Deserialize, Serialize};

pub mod decoder;
pub mod player;
pub mod preloader;
pub mod queue;
pub mod resampler;
pub mod ring;

/// Режим повтора воспроизведения.
///
/// Единый источник типа для всей системы: команды Tauri, `PlayerSnapshot`
/// и очередь используют именно этот вариант с serde-сериализацией в нижний регистр
/// (`"off" | "all" | "one"`).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    /// Воспроизведение останавливается на последнем треке.
    Off,
    /// Очередь закольцована.
    All,
    /// Повторяется текущий трек.
    One,
}

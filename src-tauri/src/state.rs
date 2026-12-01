//! Состояние приложения: соединение с БД, доступное всем командам
//! через `State<AppState>`.

use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct AppState {
    /// Единственное соединение с БД (защищено мьютексом).
    /// Долгие операции (сканирование) открывают отдельное соединение.
    pub db: Mutex<Connection>,
    /// Флаг «идёт сканирование»: сброс фонотеки и удаление папки запрещены,
    /// пока активен скан (иначе скан успеет вернуть удалённые треки).
    pub scan_in_progress: Arc<AtomicBool>,
}

impl AppState {
    pub fn new(conn: Connection) -> Self {
        Self {
            db: Mutex::new(conn),
            scan_in_progress: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Ошибка, если в данный момент идёт сканирование.
    pub fn check_not_scanning(&self) -> Result<(), String> {
        if self.scan_in_progress.load(Ordering::SeqCst) {
            return Err("Идёт сканирование фонотеки — дождитесь завершения".to_string());
        }
        Ok(())
    }
}

/// RAII-страж сканирования: снимает `scan_in_progress` при любом выходе
/// из команды (успех, ошибка, паника потока).
pub struct ScanGuard {
    flag: Arc<AtomicBool>,
}

impl ScanGuard {
    pub fn new(flag: Arc<AtomicBool>) -> Self {
        flag.store(true, Ordering::SeqCst);
        Self { flag }
    }
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_guard_sets_and_releases_flag() {
        let conn = Connection::open_in_memory().unwrap();
        let state = AppState::new(conn);
        state.check_not_scanning().expect("сначала скана сброс разрешён");

        {
            let _guard = ScanGuard::new(state.scan_in_progress.clone());
            assert!(state.scan_in_progress.load(Ordering::SeqCst));
            let err = state.check_not_scanning().unwrap_err();
            assert!(err.contains("сканирование"));
        }

        assert!(!state.scan_in_progress.load(Ordering::SeqCst));
        state.check_not_scanning().expect("после снятия стража сброс снова разрешён");
    }
}

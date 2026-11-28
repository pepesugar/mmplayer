//! Состояние приложения: соединение с БД, доступное всем командам
//! через `State<AppState>`.

use rusqlite::Connection;
use std::sync::Mutex;

pub struct AppState {
    /// Единственное соединение с БД (защищено мьютексом).
    /// Долгие операции (сканирование) открывают отдельное соединение.
    pub db: Mutex<Connection>,
}

impl AppState {
    pub fn new(conn: Connection) -> Self {
        Self { db: Mutex::new(conn) }
    }
}

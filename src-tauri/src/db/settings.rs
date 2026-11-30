//! Хранение, экспорт и импорт настроек приложения (SQLite `settings`, `folders`, `eq_presets`).
//!
//! Схема БД не изменяется — используются уже существующие таблицы `settings`,
//! `folders` и `eq_presets` из `schema.sql`.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::{self, DbError};

/// Текущая версия формата файла экспорта настроек.
pub const SETTINGS_BACKUP_FORMAT_VERSION: u32 = 1;

/// Максимальный допустимый размер файла настроек при импорте (5 МиБ).
pub const MAX_SETTINGS_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// Число полос эквалайзера (соответствует `EQ_FREQUENCIES` на фронтенде).
const EQ_BAND_COUNT: usize = 10;

/// Предельное усиление/ослабление полос и предусилителя в дБ.
const EQ_GAIN_LIMIT_DB: f64 = 12.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FolderBackup {
    pub path: String,
    #[serde(default = "default_true")]
    pub recursive: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EqPresetBackup {
    pub name: String,
    pub preamp_db: f64,
    pub bands: Vec<f64>,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsBackup {
    pub format_version: u32,
    pub app_version: String,
    pub exported_at: String,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    #[serde(default)]
    pub folders: Vec<FolderBackup>,
    #[serde(default)]
    pub eq_presets: Vec<EqPresetBackup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettingsResult {
    pub path: String,
    pub settings_count: usize,
    pub folders_count: usize,
    pub presets_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportSettingsResult {
    pub settings_count: usize,
    pub added_folders: usize,
    pub existing_folders: usize,
    pub skipped_folders: Vec<String>,
    pub imported_presets: usize,
    pub settings: BTreeMap<String, String>,
}

/// Прочитать все настройки из таблицы `settings` (отсортированы по ключу).
pub fn get_all_settings(conn: &Connection) -> Result<BTreeMap<String, String>, DbError> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings ORDER BY key ASC")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut map = BTreeMap::new();
    for item in rows {
        let (k, v) = item?;
        map.insert(k, v);
    }
    Ok(map)
}

/// Сохранить или обновить одну настройку в таблице `settings`.
pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), DbError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(DbError::InvalidFolder(
            "Ключ настройки не может быть пустым".to_string(),
        ));
    }
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![trimmed, value],
    )?;
    Ok(())
}

/// Пакетно сохранить/обновить настройки в одной транзакции.
pub fn set_settings_batch(
    conn: &Connection,
    settings: &BTreeMap<String, String>,
) -> Result<usize, DbError> {
    if settings.is_empty() {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    let mut written = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        for (key, value) in settings {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                continue;
            }
            stmt.execute(params![trimmed, value])?;
            written += 1;
        }
    }
    tx.commit()?;
    Ok(written)
}

/// Прочитать пресеты эквалайзера из таблицы `eq_presets`.
pub fn list_eq_presets(conn: &Connection) -> Result<Vec<EqPresetBackup>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT name, preamp_db, bands, is_default FROM eq_presets ORDER BY id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        let name: String = row.get(0)?;
        let preamp_db: f64 = row.get(1)?;
        let bands_json: String = row.get(2)?;
        let is_default: i64 = row.get(3)?;
        Ok((name, preamp_db, bands_json, is_default != 0))
    })?;

    let mut presets = Vec::new();
    for item in rows {
        let (name, preamp_db, bands_json, is_default) = item?;
        let bands: Vec<f64> = serde_json::from_str(&bands_json).unwrap_or_else(|_| vec![0.0; EQ_BAND_COUNT]);
        presets.push(EqPresetBackup {
            name,
            preamp_db,
            bands,
            is_default,
        });
    }
    Ok(presets)
}

/// Собрать полный снимок настроек для экспорта.
pub fn export_settings_backup(
    conn: &Connection,
    app_version: &str,
) -> Result<SettingsBackup, DbError> {
    let settings = get_all_settings(conn)?;
    let folders = db::list_folders(conn)?
        .into_iter()
        .map(|f| FolderBackup {
            path: f.path,
            recursive: f.recursive,
        })
        .collect();
    let eq_presets = list_eq_presets(conn)?;
    let exported_at: String = conn.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        [],
        |row| row.get(0),
    )?;

    Ok(SettingsBackup {
        format_version: SETTINGS_BACKUP_FORMAT_VERSION,
        app_version: app_version.to_string(),
        exported_at,
        settings,
        folders,
        eq_presets,
    })
}

/// Сериализовать снимок настроек в читаемый JSON.
pub fn serialize_settings_backup(backup: &SettingsBackup) -> Result<String, String> {
    serde_json::to_string_pretty(backup)
        .map_err(|e| format!("Не удалось сериализовать настройки в JSON: {e}"))
}

/// Разобрать и провалидировать JSON-снимок настроек.
pub fn parse_settings_backup(raw_json: &str) -> Result<SettingsBackup, String> {
    let backup: SettingsBackup = serde_json::from_str(raw_json)
        .map_err(|e| format!("Некорректный формат файла настроек: {e}"))?;

    if backup.format_version != SETTINGS_BACKUP_FORMAT_VERSION {
        return Err(format!(
            "Неподдерживаемая версия файла настроек: {} (ожидается {})",
            backup.format_version, SETTINGS_BACKUP_FORMAT_VERSION
        ));
    }

    for key in backup.settings.keys() {
        if key.trim().is_empty() {
            return Err("Файл настроек содержит пустой ключ параметра".to_string());
        }
    }

    for folder in &backup.folders {
        if folder.path.trim().is_empty() {
            return Err("Файл настроек содержит папку с пустым путём".to_string());
        }
    }

    for preset in &backup.eq_presets {
        if preset.name.trim().is_empty() {
            return Err("Файл настроек содержит пресет эквалайзера без имени".to_string());
        }
        if !preset.preamp_db.is_finite()
            || preset.preamp_db < -EQ_GAIN_LIMIT_DB
            || preset.preamp_db > EQ_GAIN_LIMIT_DB
        {
            return Err(format!(
                "Некорректное значение preampDb в пресете «{}»",
                preset.name
            ));
        }
        if preset.bands.len() != EQ_BAND_COUNT
            || preset
                .bands
                .iter()
                .any(|b| !b.is_finite() || *b < -EQ_GAIN_LIMIT_DB || *b > EQ_GAIN_LIMIT_DB)
        {
            return Err(format!(
                "Некорректные полосы эквалайзера в пресете «{}»",
                preset.name
            ));
        }
    }

    Ok(backup)
}

/// Применить снимок настроек к базе данных.
///
/// * Параметры `settings` обновляются (upsert).
/// * Пресеты `eq_presets` обновляются (upsert по имени).
/// * Папки `folders`: уже добавленные пропускаются как `existing_folders`,
///   существующие на диске добавляются (`added_folders`), а отсутствующие на
///   текущем ПК попадают в `skipped_folders` без прерывания импорта.
pub fn import_settings_backup(
    conn: &Connection,
    backup: &SettingsBackup,
) -> Result<ImportSettingsResult, DbError> {
    let tx = conn.unchecked_transaction()?;

    let mut settings_count = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        for (key, value) in &backup.settings {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                continue;
            }
            stmt.execute(params![trimmed, value])?;
            settings_count += 1;
        }
    }

    let mut imported_presets = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO eq_presets (name, preamp_db, bands, is_default)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(name) DO UPDATE SET
               preamp_db = excluded.preamp_db,
               bands = excluded.bands,
               is_default = excluded.is_default",
        )?;
        for preset in &backup.eq_presets {
            let bands_json = serde_json::to_string(&preset.bands)
                .unwrap_or_else(|_| "[0,0,0,0,0,0,0,0,0,0]".to_string());
            stmt.execute(params![
                preset.name.trim(),
                preset.preamp_db,
                bands_json,
                preset.is_default as i64
            ])?;
            imported_presets += 1;
        }
    }

    let mut added_folders = 0usize;
    let mut existing_folders = 0usize;
    let mut skipped_folders = Vec::new();

    for folder in &backup.folders {
        let folder_path = folder.path.trim();
        if folder_path.is_empty() {
            continue;
        }
        let exists_in_db: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM folders WHERE path = ?1)",
            params![folder_path],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if exists_in_db {
            existing_folders += 1;
            continue;
        }
        if !Path::new(folder_path).is_dir() {
            skipped_folders.push(folder_path.to_string());
            continue;
        }
        tx.execute(
            "INSERT INTO folders (path, recursive, added_at)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            params![folder_path, folder.recursive as i64],
        )?;
        added_folders += 1;
    }

    tx.commit()?;

    let settings = get_all_settings(conn)?;
    Ok(ImportSettingsResult {
        settings_count,
        added_folders,
        existing_folders,
        skipped_folders,
        imported_presets,
        settings,
    })
}

/// Записать JSON-файл настроек на диск.
pub fn write_backup_file(path: &Path, json: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать каталог для экспорта: {e}"))?;
        }
    }
    std::fs::write(path, json.as_bytes())
        .map_err(|e| format!("Не удалось записать файл настроек: {e}"))
}

/// Прочитать JSON-файл настроек с диска (с ограничением размера).
pub fn read_backup_file(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Не удалось открыть файл настроек: {e}"))?;
    if !meta.is_file() {
        return Err("Указанный путь не является файлом".to_string());
    }
    if meta.len() > MAX_SETTINGS_FILE_BYTES {
        return Err("Файл настроек слишком большой (максимум 5 МБ)".to_string());
    }
    std::fs::read_to_string(path)
        .map_err(|e| format!("Не удалось прочитать файл настроек: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init(&conn).unwrap();
        conn
    }

    fn unique_temp_dir(prefix: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mmplayer_{prefix}_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_crud_and_batch_upsert() {
        let conn = mem_db();
        assert!(get_all_settings(&conn).unwrap().is_empty());

        set_setting(&conn, "theme_mode", "dark").unwrap();
        set_setting(&conn, "theme_mode", "light").unwrap();

        let mut batch = BTreeMap::new();
        batch.insert("dynamic_color_scope".to_string(), "full".to_string());
        batch.insert("player_volume".to_string(), "0.75".to_string());
        assert_eq!(set_settings_batch(&conn, &batch).unwrap(), 2);

        let all = get_all_settings(&conn).unwrap();
        assert_eq!(all.get("theme_mode").map(String::as_str), Some("light"));
        assert_eq!(
            all.get("dynamic_color_scope").map(String::as_str),
            Some("full")
        );
        assert_eq!(all.get("player_volume").map(String::as_str), Some("0.75"));

        assert!(set_setting(&conn, "   ", "val").is_err());
    }

    #[test]
    fn export_and_import_roundtrip_handles_existing_and_missing_folders() {
        let temp_root = unique_temp_dir("settings_roundtrip");
        let music_dir_1 = temp_root.join("music_a");
        let music_dir_2 = temp_root.join("music_b");
        std::fs::create_dir_all(&music_dir_1).unwrap();
        std::fs::create_dir_all(&music_dir_2).unwrap();

        let src_conn = mem_db();
        set_setting(&src_conn, "theme_mode", "light").unwrap();
        set_setting(&src_conn, "dynamic_color_scope", "full").unwrap();
        db::add_folder(&src_conn, music_dir_1.to_str().unwrap(), true).unwrap();
        db::add_folder(&src_conn, music_dir_2.to_str().unwrap(), false).unwrap();

        let mut backup = export_settings_backup(&src_conn, "4.2.0").unwrap();
        assert_eq!(backup.format_version, SETTINGS_BACKUP_FORMAT_VERSION);
        assert_eq!(backup.app_version, "4.2.0");
        assert_eq!(backup.settings.len(), 2);
        assert_eq!(backup.folders.len(), 2);
        assert!(!backup.eq_presets.is_empty());

        // Добавим несуществующую папку в бэкап, имитируя перенос с другого ПК.
        let missing_dir = temp_root.join("non_existent_folder");
        backup.folders.push(FolderBackup {
            path: missing_dir.to_string_lossy().to_string(),
            recursive: true,
        });
        backup.eq_presets.push(EqPresetBackup {
            name: "Рок".to_string(),
            preamp_db: -1.5,
            bands: vec![4.0, 3.0, 1.0, 0.0, -1.0, 0.5, 2.0, 3.0, 3.5, 4.0],
            is_default: false,
        });

        // Запишем на диск и прочитаем обратно.
        let file_path = temp_root.join("export.json");
        let json = serialize_settings_backup(&backup).unwrap();
        write_backup_file(&file_path, &json).unwrap();
        let loaded_json = read_backup_file(&file_path).unwrap();
        let parsed = parse_settings_backup(&loaded_json).unwrap();
        assert_eq!(parsed.folders.len(), 3);

        // В целевой БД одна папка уже существует.
        let dst_conn = mem_db();
        db::add_folder(&dst_conn, music_dir_1.to_str().unwrap(), true).unwrap();

        let res = import_settings_backup(&dst_conn, &parsed).unwrap();
        assert_eq!(res.settings_count, 2);
        assert_eq!(res.existing_folders, 1);
        assert_eq!(res.added_folders, 1);
        assert_eq!(res.skipped_folders.len(), 1);
        assert_eq!(res.imported_presets, 2);
        assert_eq!(
            res.settings.get("theme_mode").map(String::as_str),
            Some("light")
        );

        let dst_folders = db::list_folders(&dst_conn).unwrap();
        assert_eq!(dst_folders.len(), 2);
        let dst_presets = list_eq_presets(&dst_conn).unwrap();
        assert!(dst_presets.iter().any(|p| p.name == "Рок" && p.preamp_db == -1.5));

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn parse_rejects_invalid_version_and_corrupted_eq() {
        let wrong_version = r#"{
            "formatVersion": 99,
            "appVersion": "4.2.0",
            "exportedAt": "2026-11-30T00:00:00Z",
            "settings": {},
            "folders": [],
            "eqPresets": []
        }"#;
        assert!(parse_settings_backup(wrong_version).is_err());

        let bad_bands = r#"{
            "formatVersion": 1,
            "appVersion": "4.2.0",
            "exportedAt": "2026-11-30T00:00:00Z",
            "settings": {},
            "folders": [],
            "eqPresets": [{ "name": "Bad", "preampDb": 0, "bands": [0, 0], "isDefault": false }]
        }"#;
        assert!(parse_settings_backup(bad_bands).is_err());

        let out_of_range = r#"{
            "formatVersion": 1,
            "appVersion": "4.2.0",
            "exportedAt": "2026-11-30T00:00:00Z",
            "settings": {},
            "folders": [],
            "eqPresets": [{ "name": "Loud", "preampDb": 20.0, "bands": [0,0,0,0,0,0,0,0,0,0], "isDefault": false }]
        }"#;
        assert!(parse_settings_backup(out_of_range).is_err());

        assert!(parse_settings_backup("{ not valid json").is_err());
    }
}

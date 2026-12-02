//! Экспорт и импорт плейлистов в формате M3U8 (Extended M3U, UTF-8).
//!
//! M3U8 — самый распространённый формат плейлистов (Winamp, VLC, AIMP,
//! MusicBee и др.). Пишем расширенный вариант: заголовок `#EXTM3U` и строки
//! `#EXTINF:<секунды>,<исполнитель> - <название>` перед каждым путём.
//!
//! Парсер принимает и классический M3U (без EXTINF), и M3U8: директивы `#`
//! игнорируются, значения берутся только из непустых не-комментарийных строк.
//! Пути к файлам хранятся в БД как абсолютные; относительные пути из файла
//! резолвятся относительно каталога самого плейлиста.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Одна запись распарсенного плейлиста.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M3uEntry {
    /// Путь к аудиофайлу (после резолва относительного пути, если был).
    pub path: String,
}

/// Информация о треке для экспорта (из БД).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackExportInfo {
    pub path: String,
    pub title: String,
    pub artist_name: String,
    pub duration_ms: i64,
}

/// Разобрать текст M3U/M3U8 в упорядоченный список путей.
///
/// * BOM в начале файла игнорируется;
/// * строки-комментарии (`#...`, включая `#EXTM3U` и `#EXTINF`) пропускаются;
/// * обрамляющие кавычки у пути снимаются;
/// * относительные пути резолвятся относительно `base_dir` (каталог плейлиста).
pub fn parse_m3u8(text: &str, base_dir: Option<&Path>) -> Vec<M3uEntry> {
    let mut entries = Vec::new();
    for (index, raw_line) in text.lines().enumerate() {
        let mut line = raw_line.trim();
        if index == 0 {
            line = line.trim_start_matches('\u{feff}').trim();
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut path = line.to_string();
        if path.len() >= 2 && path.starts_with('"') && path.ends_with('"') {
            path = path[1..path.len() - 1].to_string();
        }
        if path.is_empty() {
            continue;
        }
        let path = strip_file_uri(&path);
        let resolved: String = if Path::new(&path).is_absolute() || base_dir.is_none() {
            path
        } else {
            base_dir
                .map(|dir| dir.join(&path))
                .unwrap_or_else(|| PathBuf::from(&path))
                .to_string_lossy()
                .into_owned()
        };
        entries.push(M3uEntry { path: resolved });
    }
    entries
}

/// Убрать префикс file:/// или file:// из пути, если он есть.
/// Windows-пути (`file:///C:/...`) нормализуются к обратным слешам;
/// POSIX-путь (`file:///home/...`) сохраняет ведущий слеш.
fn strip_file_uri(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("file:///") {
        let tail = &path[path.len() - rest.len()..];
        // Признак Windows-пути: вторая позиция — двоеточие диска (`C:/...`).
        if tail.len() >= 2 && tail.as_bytes()[1] == b':' {
            return tail.replace('/', "\\");
        }
        // Ведущий слеш был частью префикса file:/// — возвращаем его.
        return format!("/{tail}");
    }
    if let Some(rest) = lower.strip_prefix("file://") {
        return path[path.len() - rest.len()..].to_string();
    }
    path.to_string()
}

/// Собрать текст M3U8 из списка треков БД.
pub fn render_m3u8(tracks: &[TrackExportInfo]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for track in tracks {
        let seconds = if track.duration_ms > 0 {
            track.duration_ms / 1000
        } else {
            -1
        };
        let artist = track.artist_name.trim();
        let label = if artist.is_empty() {
            track.title.trim().to_string()
        } else {
            format!("{} - {}", artist, track.title.trim())
        };
        out.push_str(&format!("#EXTINF:{seconds},{label}\n"));
        out.push_str(&track.path);
        out.push('\n');
    }
    out
}

/// Записать M3U8 в файл (UTF-8).
pub fn write_m3u8_file(target: &Path, tracks: &[TrackExportInfo]) -> Result<(), String> {
    let text = render_m3u8(tracks);
    let mut file = std::fs::File::create(target)
        .map_err(|e| format!("не удалось создать файл плейлиста {}: {e}", target.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("не удалось записать файл плейлиста: {e}"))?;
    Ok(())
}

/// Прочитать файл плейлиста как UTF-8 (некорректные байты — replacement char,
/// чтобы старые .m3u в cp1251 не роняли импорт).
pub fn read_m3u8_file(source: &Path) -> Result<String, String> {
    let bytes = std::fs::read(source)
        .map_err(|e| format!("не удалось прочитать файл плейлиста {}: {e}", source.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_extracts_paths_and_skips_directives() {
        let text = "#EXTM3U\n\
                    #EXTINF:198,Artist - Title\n\
                    C:\\Music\\a.flac\n\
                    \n\
                    # комментарий\n\
                    D:\\Music\\b.mp3\n";
        let entries = parse_m3u8(text, None);
        assert_eq!(
            entries,
            vec![
                M3uEntry { path: "C:\\Music\\a.flac".into() },
                M3uEntry { path: "D:\\Music\\b.mp3".into() },
            ]
        );
    }

    #[test]
    fn parse_strips_bom_and_quotes() {
        let text = "\u{feff}#EXTM3U\n\"C:\\Mu sic\\a.flac\"\n";
        let entries = parse_m3u8(text, None);
        assert_eq!(entries, vec![M3uEntry { path: "C:\\Mu sic\\a.flac".into() }]);
    }

    #[test]
    fn parse_resolves_relative_paths_against_base_dir() {
        let text = "#EXTM3U\nsub\\track.mp3\nC:\\abs.flac\n..\\up.mp3\n";
        let base = Path::new("C:\\Music");
        let entries = parse_m3u8(text, Some(base));
        assert_eq!(entries[0].path, "C:\\Music\\sub\\track.mp3");
        assert_eq!(entries[1].path, "C:\\abs.flac");
        assert_eq!(entries[2].path, "C:\\Music\\..\\up.mp3");
    }

    #[test]
    fn parse_strips_file_uris() {
        let text = "#EXTM3U\nfile:///C:/Music/a.flac\nfile:///home/x/b.flac\n";
        let entries = parse_m3u8(text, None);
        assert_eq!(entries[0].path, "C:\\Music\\a.flac");
        assert_eq!(entries[1].path, "/home/x/b.flac");
    }

    #[test]
    fn render_writes_extinf_with_artist_and_seconds() {
        let tracks = vec![
            TrackExportInfo {
                path: "C:\\a.flac".into(),
                title: "Song A".into(),
                artist_name: "Artist".into(),
                duration_ms: 198_450,
            },
            TrackExportInfo {
                path: "C:\\b.mp3".into(),
                title: "Song B".into(),
                artist_name: String::new(),
                duration_ms: 0,
            },
        ];
        let text = render_m3u8(&tracks);
        assert!(text.starts_with("#EXTM3U\n"));
        assert!(text.contains("#EXTINF:198,Artist - Song A\nC:\\a.flac\n"));
        assert!(text.contains("#EXTINF:-1,Song B\nC:\\b.mp3\n"));
    }

    #[test]
    fn write_then_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("mmplayer-m3u8-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("pl.m3u8");
        let tracks = vec![TrackExportInfo {
            path: "C:\\Music\\x.flac".into(),
            title: "X".into(),
            artist_name: "Y".into(),
            duration_ms: 61_000,
        }];
        write_m3u8_file(&target, &tracks).unwrap();
        let text = read_m3u8_file(&target).unwrap();
        let parsed = parse_m3u8(&text, Some(&dir));
        assert_eq!(parsed, vec![M3uEntry { path: "C:\\Music\\x.flac".into() }]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

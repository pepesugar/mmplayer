
//! Lyrics parsing and loading (.lrc / SYLT / USLT / plain).

use lofty::config::ParseOptions;
use lofty::id3::v2::{Frame, Id3v2Tag, SynchronizedTextFrame, TimestampFormat};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, TagType};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: Option<i64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLyrics {
    pub source: String,
    pub is_synced: bool,
    pub lines: Vec<LyricLine>,
}

fn parse_lrc_offset(content: &str) -> i64 {
    for raw in content.lines() {
        let raw = raw.trim();
        if raw.starts_with("[offset:") {
            if let Some(end) = raw.find("]") {
                let val = raw[8..end].trim();
                if let Ok(v) = val.parse::<i64>() {
                    return v;
                }
            }
        }
    }
    0
}

fn split_lrc_tags(line: &str) -> (Vec<&str>, &str) {
    let mut tags = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("[") {
        let after = &rest[start + 1..];
        if let Some(end) = after.find("]") {
            tags.push(&after[..end]);
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    (tags, rest)
}

fn parse_lrc_time(tag: &str) -> Option<i64> {
    let mut parts = tag.splitn(2, ":");
    let mm = parts.next()?.parse::<i64>().ok()?;
    let sec = parts.next()?;
    if let Some(dot) = sec.find(".") {
        let ss = sec[..dot].parse::<i64>().ok()?;
        let frac = &sec[dot + 1..];
        let frac_ms = match frac.len() {
            1 => frac.parse::<i64>().ok()? * 100,
            2 => frac.parse::<i64>().ok()? * 10,
            3 => frac.parse::<i64>().ok()?,
            _ => frac[..3].parse::<i64>().ok()?,
        };
        Some(mm * 60000 + ss * 1000 + frac_ms)
    } else {
        let ss = sec.parse::<i64>().ok()?;
        Some(mm * 60000 + ss * 1000)
    }
}

pub fn parse_lrc(content: &str) -> TrackLyrics {
    let offset = parse_lrc_offset(content);
    let mut timed = Vec::new();
    let mut plain = Vec::new();
    for raw in content.lines() {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let (tags, rest) = split_lrc_tags(raw);
        if raw.starts_with("[offset:") && raw.ends_with("]") {
            continue;
        }
        let text = rest.trim().to_string();
        let mut times = Vec::new();
        for tag in &tags {
            if let Some(ms) = parse_lrc_time(tag) {
                times.push(ms + offset);
            }
        }
        if times.is_empty() {
            if !text.is_empty() {
                plain.push(LyricLine { time_ms: None, text });
            }
        } else {
            for ms in times {
                timed.push(LyricLine {
                    time_ms: Some(ms),
                    text: text.clone(),
                });
            }
        }
    }
    timed.sort_by_key(|l| l.time_ms);
    // In a synced file, untimed lines are metadata/garbage and are dropped;
    // in a plain (unsynced) file every line is kept.
    let is_synced = !timed.is_empty();
    let mut lines = timed;
    if !is_synced {
        lines.extend(plain);
    }
    TrackLyrics {
        source: "lrc".to_string(),
        is_synced,
        lines,
    }
}

pub fn format_lrc(lines: &[LyricLine]) -> String {
    let mut out = String::new();
    for line in lines {
        if let Some(ms) = line.time_ms {
            let min = ms / 60000;
            let rem = ms % 60000;
            let sec = rem / 1000;
            let cent = (rem % 1000) / 10;
            out.push_str(&format!("[{:02}:{:02}.{:02}]{}\n", min, sec, cent, line.text));
        } else {
            out.push_str(&line.text);
            out.push_str("\n");
        }
    }
    out
}

fn sylt_to_lyrics(content: Vec<(u32, String)>) -> TrackLyrics {
    let mut lines: Vec<LyricLine> = content
        .into_iter()
        .map(|(ms, text)| LyricLine {
            time_ms: Some(ms as i64),
            text,
        })
        .collect();
    lines.sort_by_key(|l| l.time_ms);
    TrackLyrics {
        source: "sylt".to_string(),
        is_synced: true,
        lines,
    }
}

pub fn find_lrc_path(audio_path: &Path) -> Option<PathBuf> {
    let lrc = audio_path.with_extension("lrc");
    if lrc.exists() {
        Some(lrc)
    } else {
        None
    }
}

#[cfg(test)]
fn minimal_mp3_frame() -> Vec<u8> {
    let frame_len = 417usize;
    let frame_count = 10usize;
    let mut data = vec![0u8; frame_len * frame_count];
    for i in 0..frame_count {
        let off = i * frame_len;
        data[off] = 0xFF;
        data[off + 1] = 0xFB;
        data[off + 2] = 0x90;
        data[off + 3] = 0x00;
    }
    data
}

pub fn load_lyrics(audio_path: &Path) -> Result<Option<TrackLyrics>, String> {
    if let Some(lrc_path) = find_lrc_path(audio_path) {
        let text = std::fs::read_to_string(&lrc_path).map_err(|e| format!("read lrc: {e}"))?;
        return Ok(Some(parse_lrc(&text)));
    }

    let opts = ParseOptions::new().read_properties(false);
    let probe = Probe::open(audio_path).map_err(|e| format!("open file: {e}"))?;
    let probe = probe
        .options(opts)
        .guess_file_type()
        .map_err(|e| format!("guess file type: {e}"))?;
    let file = probe.read().map_err(|e| format!("parse tags: {e}"))?;

    if let Some(tag) = file.tag(TagType::Id3v2).cloned() {
        let id3: Id3v2Tag = tag.into();
        for frame in id3 {
            if let Frame::Binary(binary) = frame {
                if binary.id().as_str() == "SYLT" {
                    if let Ok(sylt) = SynchronizedTextFrame::parse(&binary.data, binary.flags()) {
                        if sylt.timestamp_format == TimestampFormat::MS {
                            return Ok(Some(sylt_to_lyrics(sylt.content)));
                        }
                    }
                }
            }
        }
    }

    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        if let Some(text) = tag.get_string(ItemKey::Lyrics) {
            let parsed = parse_lrc(text);
            let source = if parsed.is_synced { "sylt" } else { "plain" };
            return Ok(Some(TrackLyrics {
                source: source.to_string(),
                ..parsed
            }));
        }
        if let Some(text) = tag.get_string(ItemKey::UnsyncLyrics) {
            let lines = text
                .lines()
                .map(|l| LyricLine {
                    time_ms: None,
                    text: l.to_string(),
                })
                .collect();
            return Ok(Some(TrackLyrics {
                source: "uslt".to_string(),
                is_synced: false,
                lines,
            }));
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_table() {
        let input = "[00:01.20]line 1\r\n[00:03.40][00:05.60]line 2\r\n[offset:-500]\r\ngarbage line\r\n[01:00.00]line 3";
        let lyrics = parse_lrc(input);
        assert!(lyrics.is_synced);
        assert_eq!(lyrics.lines.len(), 4);
        assert_eq!(lyrics.lines[0].time_ms, Some(700));
        assert_eq!(lyrics.lines[0].text, "line 1");
        assert_eq!(lyrics.lines[1].time_ms, Some(2900));
        assert_eq!(lyrics.lines[1].text, "line 2");
        assert_eq!(lyrics.lines[2].time_ms, Some(5100));
        assert_eq!(lyrics.lines[2].text, "line 2");
        assert_eq!(lyrics.lines[3].time_ms, Some(59500));
        assert_eq!(lyrics.lines[3].text, "line 3");
    }

    #[test]
    fn parse_lrc_plain_lines() {
        let input = "first line\nsecond line";
        let lyrics = parse_lrc(input);
        assert!(!lyrics.is_synced);
        assert_eq!(lyrics.source, "lrc");
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].time_ms, None);
        assert_eq!(lyrics.lines[0].text, "first line");
    }

    #[test]
    fn sylt_converter() {
        let input = vec![(1200, "line 1".to_string()), (3400, "line 2".to_string())];
        let lyrics = sylt_to_lyrics(input);
        assert_eq!(lyrics.source, "sylt");
        assert!(lyrics.is_synced);
        assert_eq!(lyrics.lines[0].time_ms, Some(1200));
        assert_eq!(lyrics.lines[1].time_ms, Some(3400));
    }

    #[test]
    fn lrc_file_priority_over_embedded() {
        let dir = std::env::temp_dir()
            .join("mmplayer-lyrics-test")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("track.mp3");
        std::fs::write(&audio, minimal_mp3_frame()).unwrap();
        let lrc = dir.join("track.lrc");
        std::fs::write(&lrc, "[00:10.00]lrc line").unwrap();

        let lyrics = load_lyrics(&audio).unwrap().unwrap();
        assert_eq!(lyrics.source, "lrc");
        assert_eq!(lyrics.lines[0].time_ms, Some(10000));
        assert_eq!(lyrics.lines[0].text, "lrc line");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn uslt_via_lofty_fixture() {
        let dir = std::env::temp_dir()
            .join("mmplayer-lyrics-uslt")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("track.mp3");
        std::fs::write(&audio, minimal_mp3_frame()).unwrap();

        use lofty::config::WriteOptions;
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{ItemKey, Tag, TagExt, TagType};
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Title".to_string());
        tag.insert_text(ItemKey::UnsyncLyrics, "first line\nsecond line".to_string());
        let picture = Picture::unchecked(vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0xFF, 0xD9])
            .mime_type(MimeType::Jpeg)
            .pic_type(PictureType::CoverFront)
            .build();
        tag.push_picture(picture);
        tag.save_to_path(&audio, WriteOptions::new()).unwrap();

        let lyrics = load_lyrics(&audio).unwrap().unwrap();
        assert_eq!(lyrics.source, "uslt");
        assert!(!lyrics.is_synced);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "first line");
        assert_eq!(lyrics.lines[1].text, "second line");
        let _ = std::fs::remove_dir_all(&dir);
    }
}



//! Extraction and caching of album covers.
//!
//! Cover is always copied into covers_dir (app cache); DB stores only
//! path inside that directory. Source: embedded cover (type CoverFront) or
//! image file in track folder.

use lofty::config::ParseOptions;
use lofty::picture::{MimeType, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const FOLDER_COVER_NAMES: &[&str] = &[
    "cover.jpg",
    "cover.png",
    "folder.jpg",
    "folder.png",
    "front.jpg",
    "front.png",
    "albumart.jpg",
    "albumart.png",
];

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn ext_for_mime(mime: Option<&MimeType>) -> &str {
    match mime {
        Some(MimeType::Jpeg) => "jpg",
        Some(MimeType::Png) => "png",
        Some(MimeType::Tiff) => "tiff",
        Some(MimeType::Bmp) => "bmp",
        Some(MimeType::Gif) => "gif",
        _ => "jpg",
    }
}

fn cache_cover(covers_dir: &Path, bytes: &[u8], ext: &str) -> Result<PathBuf, String> {
    let name = format!("{:x}.{}", hash_bytes(bytes), ext);
    let path = covers_dir.join(&name);
    if !path.exists() {
        fs::create_dir_all(covers_dir).map_err(|e| format!("cover cache dir: {e}"))?;
        fs::write(&path, bytes).map_err(|e| format!("cover cache write: {e}"))?;
    }
    Ok(path)
}

fn find_folder_cover(audio_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(audio_dir).ok()?;
    let mut files: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        files.insert(name.to_lowercase(), entry.path());
    }
    for name in FOLDER_COVER_NAMES {
        if let Some(path) = files.get(*name) {
            return Some(path.clone());
        }
    }
    None
}

pub fn extract_cover(audio_path: &Path, covers_dir: &Path) -> Result<Option<String>, String> {
    let opts = ParseOptions::new().read_properties(false);
    let probe = Probe::open(audio_path).map_err(|e| format!("open file: {e}"))?;
    let probe = probe
        .options(opts)
        .guess_file_type()
        .map_err(|e| format!("guess file type: {e}"))?;
    let file = probe.read().map_err(|e| format!("parse tags: {e}"))?;

    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        let picture = tag
            .get_picture_type(PictureType::CoverFront)
            .or_else(|| tag.pictures().first());
        if let Some(pic) = picture {
            let bytes = pic.data();
            let ext = ext_for_mime(pic.mime_type());
            let cached = cache_cover(covers_dir, bytes, ext)?;
            return Ok(Some(cached.to_string_lossy().to_string()));
        }
    }

    if let Some(audio_dir) = audio_path.parent() {
        if let Some(src) = find_folder_cover(audio_dir) {
            let bytes = fs::read(&src).map_err(|e| format!("read folder cover: {e}"))?;
            let ext = src
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jpg");
            let cached = cache_cover(covers_dir, &bytes, ext)?;
            return Ok(Some(cached.to_string_lossy().to_string()));
        }
    }

    Ok(None)
}

pub fn source_hash(path: &Path, mtime_ms: i64) -> String {
    let mut hasher = DefaultHasher::new();
    path.to_string_lossy().hash(&mut hasher);
    mtime_ms.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("mmplayer-covers-test-{name}"))
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn red_jpeg() -> Vec<u8> {
        vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0xFF, 0xD9]
    }

    #[test]
    fn ext_for_mime_maps_known_types() {
        assert_eq!(ext_for_mime(Some(&MimeType::Jpeg)), "jpg");
        assert_eq!(ext_for_mime(Some(&MimeType::Png)), "png");
        assert_eq!(ext_for_mime(Some(&MimeType::Gif)), "gif");
        assert_eq!(ext_for_mime(None), "jpg");
    }

    #[test]
    fn cache_cover_writes_only_once() {
        let dir = temp_dir("cache");
        let bytes = red_jpeg();
        let path1 = cache_cover(&dir, &bytes, "jpg").unwrap();
        assert!(path1.exists());
        let metadata1 = fs::metadata(&path1).unwrap();

        let path2 = cache_cover(&dir, &bytes, "jpg").unwrap();
        assert_eq!(path1, path2);
        let metadata2 = fs::metadata(&path2).unwrap();
        assert_eq!(
            metadata1.modified().unwrap(),
            metadata2.modified().unwrap(),
            "cache must not overwrite existing file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_folder_cover_prefers_cover_jpg() {
        let dir = temp_dir("folder");
        fs::write(dir.join("albumart.png"), b"png").unwrap();
        fs::write(dir.join("cover.jpg"), b"jpg").unwrap();
        assert_eq!(
            find_folder_cover(&dir).unwrap().file_name().unwrap(),
            "cover.jpg"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_folder_cover_finds_folder_jpg() {
        let dir = temp_dir("folder-jpg");
        fs::write(dir.join("folder.jpg"), b"jpg").unwrap();
        assert_eq!(
            find_folder_cover(&dir).unwrap().file_name().unwrap(),
            "folder.jpg"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}





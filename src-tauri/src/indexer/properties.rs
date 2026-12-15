//! Свойства и теги файла для экрана «Свойства трека».
//!
//! Читает технические характеристики аудиофайла и **все** теговые блоки,
//! которые вернул `lofty` (ID3v2, Vorbis Comments, APE и т.д.), включая
//! пустые блоки — UI показывает их с пометкой «Нет записей».
//! Обложки отдаются только метаданными: байты картинки через IPC не гоняем.

use std::path::Path;

use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag};
use serde::Serialize;

/// Технические свойства аудиофайла.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileAudioProperties {
    pub file_type: String,
    pub duration_ms: i64,
    pub overall_bitrate_kbps: Option<u32>,
    pub audio_bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

/// Значения одного ключа тега (ключ может повторяться в файле).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEntry {
    /// Человекочитаемое имя ключа (русская подпись или имя варианта).
    pub key: String,
    /// Нативный ключ формата (например, `TIT2` для ID3v2 или `TITLE` для Vorbis).
    pub native_key: Option<String>,
    /// Описание кастомного ключа (`TXXX`/комментарий); пусто для обычных ключей.
    pub description: String,
    /// Все значения ключа в порядке файла.
    pub values: Vec<String>,
}

/// Один теговый блок файла. Блок может быть пустым.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagGroup {
    pub tag_type: String,
    pub entries: Vec<TagEntry>,
    pub picture_count: usize,
}

/// Метаданные обложки из тега (без самих байтов).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureInfo {
    pub tag_type: String,
    pub picture_type: String,
    pub mime_type: Option<String>,
    pub size_bytes: usize,
}

/// Полный набор свойств, читаемых из файла.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackFileProperties {
    pub audio: FileAudioProperties,
    pub tag_groups: Vec<TagGroup>,
    pub pictures: Vec<PictureInfo>,
}

/// Прочитать технические свойства и все теговые блоки файла.
///
/// Ошибка чтения файла возвращается строкой: вызывающая сторона решает,
/// показать её рядом с данными из БД или прервать операцию.
pub fn read_file_properties(path: &Path) -> Result<TrackFileProperties, String> {
    let tagged_file = Probe::open(path)
        .map_err(|e| format!("открытие файла: {e}"))?
        .guess_file_type()
        .map_err(|e| format!("определение формата: {e}"))?
        .read()
        .map_err(|e| format!("чтение метаданных: {e}"))?;

    let properties = tagged_file.properties();
    let audio = FileAudioProperties {
        file_type: format!("{:?}", tagged_file.file_type()),
        duration_ms: i64::try_from(properties.duration().as_millis()).unwrap_or(i64::MAX),
        overall_bitrate_kbps: properties.overall_bitrate(),
        audio_bitrate_kbps: properties.audio_bitrate(),
        sample_rate: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        channels: properties.channels(),
    };

    let mut tag_groups = Vec::with_capacity(tagged_file.tags().len());
    let mut pictures = Vec::new();
    for tag in tagged_file.tags() {
        let tag_type = tag_type_label(tag.tag_type());
        for picture in tag.pictures() {
            pictures.push(PictureInfo {
                tag_type: tag_type.clone(),
                picture_type: picture_type_label(picture.pic_type()),
                mime_type: picture.mime_type().map(ToString::to_string),
                size_bytes: picture.data().len(),
            });
        }
        tag_groups.push(tag_group(tag));
    }

    Ok(TrackFileProperties {
        audio,
        tag_groups,
        pictures,
    })
}

/// Сгруппировать элементы одного тега по (ключ, описание) с сохранением порядка.
fn tag_group(tag: &Tag) -> TagGroup {
    let tag_type = tag.tag_type();
    let mut entries: Vec<TagEntry> = Vec::new();

    for item in tag.items() {
        let raw_key = item.key();
        let native_key = raw_key.map_key(tag_type).map(str::to_string);
        let key = item_key_label(raw_key);
        let description = item.description().to_string();
        let value = item_value_text(item.value());

        match entries
            .iter_mut()
            .find(|entry| entry.key == key && entry.description == description)
        {
            Some(entry) => entry.values.push(value),
            None => entries.push(TagEntry {
                key,
                native_key,
                description,
                values: vec![value],
            }),
        }
    }

    TagGroup {
        tag_type: tag_type_label(tag_type),
        entries,
        picture_count: tag.pictures().len(),
    }
}

/// Строковое представление значения тега; бинарные данные не разворачиваем.
fn item_value_text(value: &ItemValue) -> String {
    match value {
        ItemValue::Text(text) | ItemValue::Locator(text) => text.clone(),
        ItemValue::Binary(bytes) => format!("<двоичные данные: {} байт>", bytes.len()),
    }
}

/// Русская подпись известных ключей; остальные показываем именем варианта.
fn item_key_label(key: ItemKey) -> String {
    let label = match key {
        ItemKey::TrackTitle => "Название",
        ItemKey::TrackArtist => "Исполнитель",
        ItemKey::TrackArtists => "Исполнители",
        ItemKey::AlbumTitle => "Альбом",
        ItemKey::AlbumArtist => "Исполнитель альбома",
        ItemKey::AlbumArtists => "Исполнители альбома",
        ItemKey::TrackNumber => "Номер трека",
        ItemKey::Genre => "Жанр",
        ItemKey::Comment => "Комментарий",
        ItemKey::Lyrics => "Текст песни",
        ItemKey::UnsyncLyrics => "Текст песни (USLT)",
        ItemKey::Composer => "Композитор",
        ItemKey::Conductor => "Дирижёр",
        ItemKey::Publisher => "Издатель",
        ItemKey::Label => "Лейбл",
        ItemKey::Isrc => "ISRC",
        ItemKey::Mood => "Настроение",
        ItemKey::CopyrightMessage => "Копирайт",
        ItemKey::EncoderSoftware => "Кодировщик",
        ItemKey::EncoderSettings => "Настройки кодировщика",
        ItemKey::FlagCompilation => "Сборник",
        ItemKey::ReleaseDate => "Дата релиза",
        other => return format!("{other:?}"),
    };
    label.to_string()
}

/// Подпись типа тегового блока.
fn tag_type_label(tag_type: lofty::tag::TagType) -> String {
    let label = match tag_type {
        lofty::tag::TagType::Id3v2 => "ID3v2",
        lofty::tag::TagType::Id3v1 => "ID3v1",
        lofty::tag::TagType::VorbisComments => "Vorbis Comments",
        lofty::tag::TagType::Ape => "APE",
        lofty::tag::TagType::Mp4Ilst => "MP4 ilst",
        lofty::tag::TagType::RiffInfo => "RIFF INFO",
        lofty::tag::TagType::AiffText => "AIFF Text",
        _ => return format!("{tag_type:?}"),
    };
    label.to_string()
}

/// Подпись типа обложки.
fn picture_type_label(picture_type: lofty::picture::PictureType) -> String {
    use lofty::picture::PictureType;
    let label = match picture_type {
        PictureType::Other => "Другое",
        PictureType::Icon => "Иконка",
        PictureType::OtherIcon => "Другая иконка",
        PictureType::CoverFront => "Обложка (спереди)",
        PictureType::CoverBack => "Обложка (сзади)",
        PictureType::Leaflet => "Вкладыш",
        PictureType::Media => "Носитель",
        PictureType::LeadArtist => "Ведущий исполнитель",
        PictureType::Artist => "Исполнитель",
        PictureType::Conductor => "Дирижёр",
        PictureType::Band => "Группа",
        PictureType::Composer => "Композитор",
        PictureType::Lyricist => "Автор текста",
        PictureType::RecordingLocation => "Место записи",
        PictureType::DuringRecording => "Во время записи",
        PictureType::DuringPerformance => "Во время выступления",
        PictureType::ScreenCapture => "Скриншот",
        PictureType::Illustration => "Иллюстрация",
        PictureType::BandLogo => "Логотип группы",
        PictureType::PublisherLogo => "Логотип издателя",
        PictureType::Undefined(_) => "Не определено",
        _ => return format!("{picture_type:?}"),
    };
    label.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{TagExt, TagItem, TagType};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("mmplayer-props-{name}-{stamp}"));
        std::fs::create_dir_all(&dir).expect("временный каталог");
        dir
    }

    /// Минимальный валидный MP3: 10 кадров MPEG1 Layer III по 417 байт.
    fn write_minimal_mp3(path: &Path) {
        let mut frame = vec![0u8; 417];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        let mut data = Vec::with_capacity(frame.len() * 10);
        for _ in 0..10 {
            data.extend_from_slice(&frame);
        }
        std::fs::write(path, data).expect("mp3-фикстура");
    }

    #[test]
    fn empty_tag_block_is_kept() {
        let tag = Tag::new(TagType::Id3v2);
        let group = tag_group(&tag);
        assert_eq!(group.tag_type, "ID3v2");
        assert!(group.entries.is_empty());
        assert_eq!(group.picture_count, 0);
    }

    #[test]
    fn repeated_key_values_are_grouped() {
        let mut tag = Tag::new(TagType::Id3v2);
        tag.push(TagItem::new(
            ItemKey::TrackArtist,
            ItemValue::Text("Первый".into()),
        ));
        tag.push(TagItem::new(
            ItemKey::TrackArtist,
            ItemValue::Text("Второй".into()),
        ));

        let group = tag_group(&tag);
        assert_eq!(group.entries.len(), 1);
        assert_eq!(group.entries[0].key, "Исполнитель");
        assert_eq!(group.entries[0].values, vec!["Первый", "Второй"]);
        assert_eq!(group.entries[0].native_key.as_deref(), Some("TPE1"));
    }

    #[test]
    fn binary_value_is_summarized() {
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert(TagItem::new(
            ItemKey::Comment,
            ItemValue::Binary(vec![1, 2, 3]),
        ));

        let group = tag_group(&tag);
        assert_eq!(group.entries[0].key, "Комментарий");
        assert_eq!(group.entries[0].values, vec!["<двоичные данные: 3 байт>"]);
    }

    #[test]
    fn reads_audio_properties_and_pictures_from_mp3() {
        let dir = temp_dir("read");
        let path = dir.join("sample.mp3");
        write_minimal_mp3(&path);

        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Название".into());
        tag.insert_text(ItemKey::Genre, "Rock".into());
        tag.push_picture(
            Picture::unchecked(vec![0xFF, 0xD8, 0xFF, 0xD9])
                .mime_type(MimeType::Jpeg)
                .pic_type(PictureType::CoverFront)
                .build(),
        );
        tag.save_to_path(&path, WriteOptions::new())
            .expect("запись тега");

        let props = read_file_properties(&path).expect("свойства файла");
        assert_eq!(props.audio.sample_rate, Some(44_100));
        assert_eq!(props.audio.channels, Some(2));
        assert!(props.audio.duration_ms > 0);
        assert_eq!(props.tag_groups.len(), 1);
        assert_eq!(props.tag_groups[0].tag_type, "ID3v2");
        assert_eq!(props.tag_groups[0].picture_count, 1);
        assert_eq!(props.pictures.len(), 1);
        assert_eq!(props.pictures[0].mime_type.as_deref(), Some("image/jpeg"));
        assert_eq!(props.pictures[0].size_bytes, 4);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_returns_error() {
        let dir = temp_dir("missing");
        let err = read_file_properties(&dir.join("nope.mp3")).unwrap_err();
        assert!(err.contains("открытие файла"), "неожиданная ошибка: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

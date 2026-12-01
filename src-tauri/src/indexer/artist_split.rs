//! Разделение строки исполнителей из тегов на отдельных артистов.
//!
//! Совместные треки и альбомы обычно помечены одной строкой («A, B»,
//! «A feat. B»). Хранить её как единственного «склеенного» артиста в БД
//! нельзя — ломает просмотр фонотеки. Этот модуль разбивает строку на
//! отдельных артистов с защитой имён, содержащих сепараторы:
//!
//! * нативные многозначные теги (несколько значений TPE1/ARTIST) не режутся —
//!   они уже разбиты теггером;
//! * всегда разделяют: `;`, `/` с пробелами вокруг, слова-разделители
//!   `feat.` / `feat` / `ft.` / `ft` / `featuring` / `vs.` / `vs` / `x`;
//! * запятая разделяет только после проверок защиты (см. ниже);
//! * `&` и одиночный `/` без пробелов НЕ разделяют (Simon & Garfunkel, AC/DC).
//!
//! Защита запятой (не резать):
//! 1. накопленная часть строки совпадает с началом исключения — встроенного
//!    (Earth, Wind & Fire, Tyler, The Creator, ...) или пользовательского
//!    (список хранится в `settings`);
//! 2. начало строки совпадает со значением ALBUMARTIST этого трека или
//!    известного из БД исполнителя альбома;
//! 3. следующая часть начинается с `The ` (Tyler, The Creator).

use std::collections::HashSet;

/// Встроенный список исключений: имена с запятой, которые нельзя разбивать.
/// Пользовательский список (`settings`) расширяет его, не заменяет.
pub const BUILTIN_EXCEPTIONS: &[&str] = &[
    "Earth, Wind & Fire",
    "Tyler, The Creator",
    "Crosby, Stills, Nash & Young",
    "Crosby, Stills & Nash",
    "Blood, Sweat & Tears",
    "Emerson, Lake & Palmer",
    "Black Country, New Road",
];

/// Отдельные слова (без учёта регистра), которые работают как разделители.
const KEYWORD_SEPARATORS: &[&str] = &[
    "featuring", "feat.", "feat", "ft.", "ft", "vs.", "vs", "x", "/",
];

/// Параметры разделения.
#[derive(Debug, Clone, Default)]
pub struct SplitOptions {
    /// Пользовательские исключения (дополняют [`BUILTIN_EXCEPTIONS`]).
    pub exceptions: Vec<String>,
    /// Защищённые префиксы: значения ALBUMARTIST (тег трека, известные из БД
    /// исполнители альбомов). Имя артиста, совпадающее с таким префиксом,
    /// не разбивается по запятой.
    pub protected: Vec<String>,
}

impl SplitOptions {
    /// Готовый набор: встроенные + пользовательские исключения и protected.
    pub fn new(extra_exceptions: &[String], protected: &[String]) -> Self {
        SplitOptions {
            exceptions: extra_exceptions.to_vec(),
            protected: protected.to_vec(),
        }
    }
}

/// Разбить строку исполнителей тега на отдельных артистов.
///
/// * пустая строка → пустой список;
/// * дубликаты (без учёта регистра) убираются с сохранением первого вхождения;
/// * порядок следования сохраняется.
pub fn split_artist_names(raw: &str, opts: &SplitOptions) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    // Нулевой байт — внутренний разделитель многозначных ID3v2-тегов (TPE1
    // хранит несколько значений через \0). Разделяем безусловно.
    let normalized = trimmed.replace('\0', "; ");
    let lower = normalized.to_lowercase();

    // Защищённые префиксы (встроенные и пользовательские исключения +
    // ALBUMARTIST), нижний регистр, без дублей.
    let mut protected: Vec<String> = Vec::new();
    let mut seen_protected: HashSet<String> = HashSet::new();
    for name in BUILTIN_EXCEPTIONS
        .iter()
        .map(|s| s.to_string())
        .chain(opts.exceptions.iter().cloned())
        .chain(opts.protected.iter().cloned())
    {
        let p = name.trim().to_lowercase();
        if !p.is_empty() && seen_protected.insert(p.clone()) {
            protected.push(p);
        }
    }

    // --- Проход 1: какие запятые защищены от разделения ---
    // Идём по запятым слева направо. Незащищённая запятая обрезает сегмент
    // (seg_start продвигается), защищённая — нет.
    let mut protected_commas: HashSet<usize> = HashSet::new();
    let mut seg_start = 0usize;
    for (i, ch) in normalized.char_indices() {
        if ch != ',' {
            continue;
        }
        let head_rest = &lower[seg_start..];
        let head_start = seg_start + (head_rest.len() - head_rest.trim_start().len());
        let head = &lower[head_start..];
        // 1) и 2): головка начинается с защищённого имени, и запятая лежит
        //    строго внутри него (запятая на самой границе имени — разделитель).
        let guarded = protected
            .iter()
            .any(|p| head.starts_with(p) && head_start + p.len() > i);
        // 3): следующая часть начинается с «The ».
        let next_is_the = lower[i + 1..].trim_start().starts_with("the ");
        if guarded || next_is_the {
            protected_commas.insert(i);
        } else {
            seg_start = i + 1;
        }
    }

    // --- Проход 2: диапазоны слов-разделителей, которые вырезаются целиком ---
    // Слово работает как разделитель, только если у него есть непробельное
    // содержимое с обеих сторон: «A feat. B», «A x B» — да; хвостовое «X»
    // после запятой («A, X») — это имя артиста, его сохраняем.
    let mut cut_ranges: Vec<(usize, usize)> = Vec::new();
    for (start, word) in word_spans(&normalized) {
        let w = word.to_lowercase();
        if KEYWORD_SEPARATORS.contains(&w.as_str())
            && !normalized[..start].trim().is_empty()
            && !normalized[start + word.len()..].trim().is_empty()
        {
            cut_ranges.push((start, start + word.len()));
        }
    }

    // --- Проход 3: сборка сегментов ---
    let mut segments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut range_idx = 0usize;
    let mut i = 0usize;
    while i < normalized.len() {
        if range_idx < cut_ranges.len() && i >= cut_ranges[range_idx].0 {
            // Слово-разделитель: обрезаем сегмент и перепрыгиваем слово.
            if !current.trim().is_empty() {
                segments.push(current.trim().to_string());
            }
            current.clear();
            i = cut_ranges[range_idx].1;
            range_idx += 1;
            continue;
        }
        let ch = normalized[i..].chars().next().unwrap_or(';');
        let is_cut = ch == ';' || (ch == ',' && !protected_commas.contains(&i));
        if is_cut {
            if !current.trim().is_empty() {
                segments.push(current.trim().to_string());
            }
            current.clear();
            i += ch.len_utf8();
            continue;
        }
        current.push(ch);
        i += ch.len_utf8();
    }
    if !current.trim().is_empty() {
        segments.push(current.trim().to_string());
    }

    // Дедупликация без учёта регистра, порядок сохраняется.
    let mut result: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for s in segments {
        let key = s.to_lowercase();
        if seen.insert(key) {
            result.push(s);
        }
    }
    result
}

/// Диапазоны слов, разделённых пробельными символами: `(начало, слово)`.
fn word_spans(s: &str) -> Vec<(usize, &str)> {
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in s.char_indices() {
        if ch.is_whitespace() {
            if let Some(beg) = start.take() {
                spans.push((beg, &s[beg..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(beg) = start {
        spans.push((beg, &s[beg..]));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(raw: &str) -> Vec<String> {
        split_artist_names(raw, &SplitOptions::default())
    }

    fn split_with_protected(raw: &str, protected: &[&str]) -> Vec<String> {
        let opts = SplitOptions::new(
            &[],
            &protected.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        split_artist_names(raw, &opts)
    }

    #[test]
    fn empty_and_single_artist_unchanged() {
        assert!(split("").is_empty());
        assert!(split("   ").is_empty());
        assert_eq!(split("Daft Punk"), vec!["Daft Punk"]);
        assert_eq!(split("  Radiohead  "), vec!["Radiohead"]);
    }

    #[test]
    fn splits_on_commas_semicolons_and_features() {
        assert_eq!(split("A, B"), vec!["A", "B"]);
        assert_eq!(split("A;B"), vec!["A", "B"]);
        assert_eq!(split("A; B"), vec!["A", "B"]);
        assert_eq!(split("A, B, C"), vec!["A", "B", "C"]);
        assert_eq!(split("A feat. B"), vec!["A", "B"]);
        assert_eq!(split("A feat B"), vec!["A", "B"]);
        assert_eq!(split("A ft. B"), vec!["A", "B"]);
        assert_eq!(split("A featuring B"), vec!["A", "B"]);
        assert_eq!(split("A vs. B"), vec!["A", "B"]);
        assert_eq!(split("A VS B"), vec!["A", "B"]);
        assert_eq!(split("A x B"), vec!["A", "B"]);
        assert_eq!(split("A / B"), vec!["A", "B"]);
    }

    #[test]
    fn ampersand_and_solid_slash_are_not_separators() {
        assert_eq!(split("Simon & Garfunkel"), vec!["Simon & Garfunkel"]);
        assert_eq!(split("AC/DC"), vec!["AC/DC"]);
        assert_eq!(split("AC/DC & Muse"), vec!["AC/DC & Muse"]);
    }

    #[test]
    fn builtin_exceptions_not_split() {
        assert_eq!(split("Earth, Wind & Fire"), vec!["Earth, Wind & Fire"]);
        assert_eq!(split("Tyler, The Creator"), vec!["Tyler, The Creator"]);
        assert_eq!(
            split("Crosby, Stills, Nash & Young"),
            vec!["Crosby, Stills, Nash & Young"]
        );
        assert_eq!(
            split("Blood, Sweat & Tears"),
            vec!["Blood, Sweat & Tears"]
        );
        assert_eq!(
            split("Emerson, Lake & Palmer"),
            vec!["Emerson, Lake & Palmer"]
        );
        assert_eq!(
            split("Black Country, New Road"),
            vec!["Black Country, New Road"]
        );
    }

    #[test]
    fn exception_followed_by_other_artist_still_splits() {
        assert_eq!(
            split("Earth, Wind & Fire, A"),
            vec!["Earth, Wind & Fire", "A"]
        );
        assert_eq!(
            split("A, Earth, Wind & Fire"),
            vec!["A", "Earth, Wind & Fire"]
        );
        assert_eq!(
            split("Tyler, The Creator, B"),
            vec!["Tyler, The Creator", "B"]
        );
    }

    #[test]
    fn next_part_starting_with_the_is_not_split() {
        assert_eq!(split("Tyler, The Creator"), vec!["Tyler, The Creator"]);
        assert_eq!(split("A, The Weeknd"), vec!["A, The Weeknd"]);
    }

    #[test]
    fn album_artist_prefix_protects_comma() {
        assert_eq!(
            split_with_protected("Earth, Wind & Fire", &["Earth, Wind & Fire"]),
            vec!["Earth, Wind & Fire"]
        );
        assert_eq!(
            split_with_protected("Earth, Wind & Fire, X", &["Earth, Wind & Fire"]),
            vec!["Earth, Wind & Fire", "X"]
        );
    }

    #[test]
    fn user_exceptions_extend_builtin_list() {
        let opts = SplitOptions::new(
            &["Gentil, Feroz & Malo".to_string()],
            &[],
        );
        assert_eq!(
            split_artist_names("Gentil, Feroz & Malo", &opts),
            vec!["Gentil, Feroz & Malo"]
        );
        // Встроенные исключения по-прежнему работают.
        assert_eq!(
            split_artist_names("Earth, Wind & Fire", &opts),
            vec!["Earth, Wind & Fire"]
        );
    }

    #[test]
    fn dedupes_case_insensitively_and_keeps_first_spelling() {
        assert_eq!(split("A, a, A"), vec!["A"]);
        assert_eq!(split("Radiohead, radiohead"), vec!["Radiohead"]);
    }

    #[test]
    fn null_byte_is_always_a_separator() {
        assert_eq!(split("A\0B"), vec!["A", "B"]);
        assert_eq!(split("A\0B, C"), vec!["A", "B", "C"]);
    }

    #[test]
    fn trims_whitespace_around_parts() {
        assert_eq!(split("  A ,   B  "), vec!["A", "B"]);
        assert_eq!(split("A ,B"), vec!["A", "B"]);
    }

    #[test]
    fn keyword_inside_a_word_is_not_a_separator() {
        // «Xor», «Vstar», «Featboy» — не слова-разделители.
        assert_eq!(split("Xor"), vec!["Xor"]);
        assert_eq!(split("Maxim"), vec!["Maxim"]);
        assert_eq!(split("Exile"), vec!["Exile"]);
    }
}

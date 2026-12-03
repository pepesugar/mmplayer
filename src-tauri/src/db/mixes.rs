//! Генерация автоматических подборок (миксов) локально из SQLite:
//!
//! * **Микс дня** (`daily`, обновляется раз в день): частые треки + близкие
//!   по жанрам и исполнителям (+ разнообразный фолбэк при отсутствии истории).
//! * **Открытия недели** (`weekly`, обновляется раз в неделю): треки с нулём
//!   прослушиваний или давно не воспроизводившиеся.
//! * **3 микса по жанрам** (`genre`, обновляются раз в день): 3 случайных жанра
//!   из популярных в фонотеке (по 25–30 треков), с фолбэком на популярных
//!   исполнителей, если жанров в тегах меньше трёх.
//!
//! Выборки детерминированы по текущему дню / ISO-неделе, поэтому микс остаётся
//! стабильным в течение своего периода и не перетасовывается при перезапусках.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

const MIX_DAILY_LIMIT: usize = 30;
const MIX_DAILY_CORE_LIMIT: usize = 15;
const MIX_WEEKLY_LIMIT: usize = 30;
const GENRE_MIX_SLOTS: usize = 3;
const GENRE_MIN_POPULAR_TRACKS: usize = 5;
const GENRE_MIN_LEN: usize = 25;
const GENRE_MAX_LEN: usize = 30;

/// Автоматически собранный микс для главного экрана.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MixItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub genre: Option<String>,
    pub track_ids: Vec<i64>,
}

#[derive(Debug, Clone)]
struct CandidateTrack {
    id: i64,
    artist_id: Option<i64>,
    album_id: Option<i64>,
}

/// Текущие детерминированные корзины времени: `(day_bucket, week_bucket)`.
/// * `day_bucket` — номер календарного дня UTC от эпохи Unix (меняется раз в сутки).
/// * `week_bucket` — номер недели с началом в понедельник (1970-01-01 был четвергом,
///   поэтому сдвиг `+ 3` выравнивает смену корзины на понедельник 00:00 UTC).
pub fn current_time_buckets() -> (i64, i64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day_bucket = secs.div_euclid(86_400);
    let week_bucket = (day_bucket + 3).div_euclid(7);
    (day_bucket, week_bucket)
}

/// Сгенерировать актуальные миксы на текущую дату/неделю.
pub fn get_mixes(conn: &Connection) -> Result<Vec<MixItem>, rusqlite::Error> {
    let (day_bucket, week_bucket) = current_time_buckets();
    build_mixes_for_buckets(conn, day_bucket, week_bucket)
}

/// Чистая детерминированная точка входа для генерации миксов под заданные
/// корзины дня и недели (удобно для модульных тестов).
pub fn build_mixes_for_buckets(
    conn: &Connection,
    day_bucket: i64,
    week_bucket: i64,
) -> Result<Vec<MixItem>, rusqlite::Error> {
    let total_available: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tracks WHERE available = 1",
        [],
        |row| row.get(0),
    )?;
    if total_available == 0 {
        return Ok(Vec::new());
    }

    let mut mixes = Vec::with_capacity(2 + GENRE_MIX_SLOTS);

    if let Some(daily) = build_daily_mix(conn, day_bucket)? {
        mixes.push(daily);
    }
    if let Some(weekly) = build_weekly_mix(conn, week_bucket)? {
        mixes.push(weekly);
    }

    let genre_mixes = build_genre_or_artist_mixes(conn, day_bucket)?;
    mixes.extend(genre_mixes);

    Ok(mixes)
}

// ---------------------------------------------------------------------------
// Детерминированный ГПСЧ (SplitMix64) и диверсификация по альбомам/артистам
// ---------------------------------------------------------------------------

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn from_seed(salt: &str, bucket: i64) -> Self {
        let mut h: u64 = 0xcbf29ce484222325;
        for byte in salt.as_bytes() {
            h ^= *byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        for byte in bucket.to_le_bytes() {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        Self { state: h }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        if slice.len() <= 1 {
            return;
        }
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

/// Выбирает до `limit` треков из уже перемешанного пула, распределяя их
/// между разными альбомами и избегая подряд идущих треков одного альбома/артиста.
fn spread_tracks(mut pool: Vec<CandidateTrack>, limit: usize) -> Vec<CandidateTrack> {
    if pool.is_empty() || limit == 0 {
        return Vec::new();
    }

    let target = pool.len().min(limit);
    let mut picked: Vec<CandidateTrack> = Vec::with_capacity(target);
    let mut album_counts: HashMap<Option<i64>, usize> = HashMap::new();
    let mut last_album: Option<i64> = None;
    let mut last_artist: Option<i64> = None;

    while picked.len() < target && !pool.is_empty() {
        let min_album_count = pool
            .iter()
            .map(|c| *album_counts.get(&c.album_id).unwrap_or(&0))
            .min()
            .unwrap_or(0);

        // Приоритет 1: альбом с минимальным числом взятых треков + другой альбом и другой артист.
        let idx = pool
            .iter()
            .position(|c| {
                *album_counts.get(&c.album_id).unwrap_or(&0) == min_album_count
                    && (last_album.is_none() || c.album_id != last_album)
                    && (last_artist.is_none() || c.artist_id != last_artist)
            })
            // Приоритет 2: альбом с минимальным числом взятых треков + другой альбом.
            .or_else(|| {
                pool.iter().position(|c| {
                    *album_counts.get(&c.album_id).unwrap_or(&0) == min_album_count
                        && (last_album.is_none() || c.album_id != last_album)
                })
            })
            // Приоритет 3: любой трек из другого альбома.
            .or_else(|| {
                pool.iter()
                    .position(|c| last_album.is_none() || c.album_id != last_album)
            })
            // Приоритет 4: первый оставшийся.
            .unwrap_or(0);

        let item = pool.remove(idx);
        *album_counts.entry(item.album_id).or_insert(0) += 1;
        last_album = item.album_id;
        last_artist = item.artist_id;
        picked.push(item);
    }

    picked
}

/// Упорядочивает итоговый набор треков так, чтобы треки из одного альбома
/// (и по возможности одного артиста) не стояли подряд.
fn interleave_order(tracks: Vec<CandidateTrack>) -> Vec<i64> {
    let count = tracks.len();
    spread_tracks(tracks, count)
        .into_iter()
        .map(|t| t.id)
        .collect()
}

// ---------------------------------------------------------------------------
// 1. Микс дня (обновляется раз в день)
// ---------------------------------------------------------------------------

fn build_daily_mix(
    conn: &Connection,
    day_bucket: i64,
) -> Result<Option<MixItem>, rusqlite::Error> {
    // Шаг 1: наиболее часто прослушиваемые треки (ядро).
    let mut core_stmt = conn.prepare(
        "SELECT id, artist_id, album_id
         FROM tracks
         WHERE available = 1 AND play_count > 0
         ORDER BY play_count DESC, total_played_ms DESC, id ASC
         LIMIT 60",
    )?;
    let mut core_candidates: Vec<CandidateTrack> = core_stmt
        .query_map([], |row| {
            Ok(CandidateTrack {
                id: row.get(0)?,
                artist_id: row.get(1)?,
                album_id: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let has_history = !core_candidates.is_empty();
    let mut rng_core = SplitMix64::from_seed("daily-core", day_bucket);
    rng_core.shuffle(&mut core_candidates);

    let mut chosen = spread_tracks(core_candidates, MIX_DAILY_CORE_LIMIT);
    let mut seen_ids: HashSet<i64> = chosen.iter().map(|t| t.id).collect();

    // Шаг 2: близкие по жанрам и исполнителям (из ядра и «Избранного»).
    if chosen.len() < MIX_DAILY_LIMIT {
        let mut similar = load_similar_to_preferences(conn, &seen_ids)?;
        let mut rng_sim = SplitMix64::from_seed("daily-similar", day_bucket);
        rng_sim.shuffle(&mut similar);
        let need = MIX_DAILY_LIMIT - chosen.len();
        for item in spread_tracks(similar, need) {
            if seen_ids.insert(item.id) {
                chosen.push(item);
            }
        }
    }

    // Шаг 3: добор из всей фонотеки (работает и на «холодном старте» без истории).
    if chosen.len() < MIX_DAILY_LIMIT {
        let mut all_stmt = conn.prepare(
            "SELECT id, artist_id, album_id
             FROM tracks
             WHERE available = 1
             ORDER BY id ASC",
        )?;
        let mut fill_candidates: Vec<CandidateTrack> = all_stmt
            .query_map([], |row| {
                Ok(CandidateTrack {
                    id: row.get(0)?,
                    artist_id: row.get(1)?,
                    album_id: row.get(2)?,
                })
            })?
            .filter_map(|r| match r {
                Ok(c) if !seen_ids.contains(&c.id) => Some(Ok(c)),
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut rng_fill = SplitMix64::from_seed("daily-fill", day_bucket);
        rng_fill.shuffle(&mut fill_candidates);
        let need = MIX_DAILY_LIMIT - chosen.len();
        for item in spread_tracks(fill_candidates, need) {
            if seen_ids.insert(item.id) {
                chosen.push(item);
            }
        }
    }

    if chosen.is_empty() {
        return Ok(None);
    }

    let mut rng_order = SplitMix64::from_seed("daily-order", day_bucket);
    rng_order.shuffle(&mut chosen);
    let track_ids = interleave_order(chosen);

    Ok(Some(MixItem {
        id: "mix-daily".to_string(),
        kind: "daily".to_string(),
        title: "Микс дня".to_string(),
        subtitle: if has_history {
            "Частые и похожие треки".to_string()
        } else {
            "Подборка из вашей фонотеки".to_string()
        },
        genre: None,
        track_ids,
    }))
}

/// Находит доступные треки, совпадающие по жанру или исполнителю с часто
/// прослушиваемыми или избранными треками, исключая `exclude_ids`.
fn load_similar_to_preferences(
    conn: &Connection,
    exclude_ids: &HashSet<i64>,
) -> Result<Vec<CandidateTrack>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "WITH seed_tracks AS (
            SELECT id, artist_id FROM tracks WHERE available = 1 AND play_count > 0
            UNION
            SELECT t.id, t.artist_id
            FROM playlist_tracks pt
            JOIN playlists p ON p.id = pt.playlist_id
            JOIN tracks t ON t.id = pt.track_id
            WHERE p.system_key = 'favorites' AND t.available = 1
        ),
        seed_artists AS (
            -- Все участники коллабораций seed-треков, а не только основной.
            SELECT DISTINCT ta.artist_id
            FROM track_artists ta
            JOIN seed_tracks st ON st.id = ta.track_id
        ),
        seed_genres AS (
            SELECT DISTINCT tg.genre_id
            FROM track_genres tg
            JOIN seed_tracks st ON st.id = tg.track_id
        )
        SELECT DISTINCT t.id, t.artist_id, t.album_id
        FROM tracks t
        LEFT JOIN track_genres tg ON tg.track_id = t.id
        WHERE t.available = 1
          AND (
              -- Трек совпадает по исполнителю, если хоть один junction-артист
              -- встречается среди seed-артистов.
              EXISTS (
                  SELECT 1 FROM track_artists ta
                  WHERE ta.track_id = t.id
                    AND ta.artist_id IN (SELECT artist_id FROM seed_artists)
              )
              OR tg.genre_id IN (SELECT genre_id FROM seed_genres)
          )
        ORDER BY t.id ASC",
    )?;

    let rows = stmt.query_map([], |row| {
        Ok(CandidateTrack {
            id: row.get(0)?,
            artist_id: row.get(1)?,
            album_id: row.get(2)?,
        })
    })?;

    let mut result = Vec::new();
    for row in rows {
        let candidate = row?;
        if !exclude_ids.contains(&candidate.id) {
            result.push(candidate);
        }
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// 2. Открытия недели (обновляется раз в неделю)
// ---------------------------------------------------------------------------

fn build_weekly_mix(
    conn: &Connection,
    week_bucket: i64,
) -> Result<Option<MixItem>, rusqlite::Error> {
    // Приоритет 1: треки с нулём прослушиваний.
    let mut unplayed_stmt = conn.prepare(
        "SELECT id, artist_id, album_id
         FROM tracks
         WHERE available = 1 AND play_count = 0
         ORDER BY id ASC",
    )?;
    let mut unplayed: Vec<CandidateTrack> = unplayed_stmt
        .query_map([], |row| {
            Ok(CandidateTrack {
                id: row.get(0)?,
                artist_id: row.get(1)?,
                album_id: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut rng_unplayed = SplitMix64::from_seed("weekly-unplayed", week_bucket);
    rng_unplayed.shuffle(&mut unplayed);

    let mut chosen = spread_tracks(unplayed, MIX_WEEKLY_LIMIT);
    let mut seen_ids: HashSet<i64> = chosen.iter().map(|t| t.id).collect();

    // Приоритет 2: давно не воспроизводившиеся треки.
    if chosen.len() < MIX_WEEKLY_LIMIT {
        let mut stale_stmt = conn.prepare(
            "SELECT id, artist_id, album_id
             FROM tracks
             WHERE available = 1 AND play_count > 0
             ORDER BY COALESCE(last_played_at, '') ASC, play_count ASC, id ASC",
        )?;
        let stale_all: Vec<CandidateTrack> = stale_stmt
            .query_map([], |row| {
                Ok(CandidateTrack {
                    id: row.get(0)?,
                    artist_id: row.get(1)?,
                    album_id: row.get(2)?,
                })
            })?
            .filter_map(|r| match r {
                Ok(c) if !seen_ids.contains(&c.id) => Some(Ok(c)),
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            })
            .collect::<Result<Vec<_>, _>>()?;

        let need = MIX_WEEKLY_LIMIT - chosen.len();
        // Берём наиболее «старую» часть пула (минимум need * 2, чтобы сохранить разнообразие).
        let stale_window = stale_all.len().min((need * 2).max(30));
        let mut stale_pool = stale_all.into_iter().take(stale_window).collect::<Vec<_>>();

        let mut rng_stale = SplitMix64::from_seed("weekly-stale", week_bucket);
        rng_stale.shuffle(&mut stale_pool);

        for item in spread_tracks(stale_pool, need) {
            if seen_ids.insert(item.id) {
                chosen.push(item);
            }
        }
    }

    if chosen.is_empty() {
        return Ok(None);
    }

    let track_ids = interleave_order(chosen);

    Ok(Some(MixItem {
        id: "mix-weekly".to_string(),
        kind: "weekly".to_string(),
        title: "Открытия недели".to_string(),
        subtitle: "Непрослушанные и забытые треки".to_string(),
        genre: None,
        track_ids,
    }))
}

// ---------------------------------------------------------------------------
// 3. 3 микса по жанрам (обновляются раз в день; фолбэк на исполнителей)
// ---------------------------------------------------------------------------

fn target_genre_mix_len(salt: &str, day_bucket: i64) -> usize {
    let mut rng = SplitMix64::from_seed(salt, day_bucket);
    let span = (GENRE_MAX_LEN - GENRE_MIN_LEN + 1) as u64;
    GENRE_MIN_LEN + (rng.next_u64() % span) as usize
}

fn build_genre_or_artist_mixes(
    conn: &Connection,
    day_bucket: i64,
) -> Result<Vec<MixItem>, rusqlite::Error> {
    let mut mixes = build_genre_mixes(conn, day_bucket)?;
    if mixes.len() < GENRE_MIX_SLOTS {
        let remaining = GENRE_MIX_SLOTS - mixes.len();
        let artist_mixes = build_artist_fallback_mixes(conn, day_bucket, remaining)?;
        mixes.extend(artist_mixes);
    }
    Ok(mixes)
}

fn build_genre_mixes(
    conn: &Connection,
    day_bucket: i64,
) -> Result<Vec<MixItem>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.name, COUNT(DISTINCT t.id) AS cnt
         FROM genres g
         JOIN track_genres tg ON tg.genre_id = g.id
         JOIN tracks t ON t.id = tg.track_id
         WHERE t.available = 1 AND TRIM(g.name) != ''
         GROUP BY g.id, g.name
         ORDER BY cnt DESC, g.id ASC",
    )?;
    let all_genres: Vec<(i64, String, usize)> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? as usize,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if all_genres.is_empty() {
        return Ok(Vec::new());
    }

    // Отбираем популярные жанры (минимум 5 треков; если их меньше 3 — ослабляем порог).
    let popular_strict: Vec<(i64, String, usize)> = all_genres
        .iter()
        .filter(|(_, _, cnt)| *cnt >= GENRE_MIN_POPULAR_TRACKS)
        .cloned()
        .collect();

    let source = if popular_strict.len() >= GENRE_MIX_SLOTS {
        popular_strict
    } else {
        all_genres
    };

    let pool_size = source.len().min(source.len().div_ceil(2).max(8));
    let mut pool = source.into_iter().take(pool_size).collect::<Vec<_>>();

    let mut rng_pool = SplitMix64::from_seed("genre-pool", day_bucket);
    rng_pool.shuffle(&mut pool);
    pool.truncate(GENRE_MIX_SLOTS);

    let mut result = Vec::with_capacity(pool.len());
    for (genre_id, genre_name, _) in pool {
        let mut tracks_stmt = conn.prepare(
            "SELECT DISTINCT t.id, t.artist_id, t.album_id
             FROM tracks t
             JOIN track_genres tg ON tg.track_id = t.id
             WHERE t.available = 1 AND tg.genre_id = ?1
             ORDER BY t.id ASC",
        )?;
        let mut candidates: Vec<CandidateTrack> = tracks_stmt
            .query_map([genre_id], |row| {
                Ok(CandidateTrack {
                    id: row.get(0)?,
                    artist_id: row.get(1)?,
                    album_id: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        if candidates.is_empty() {
            continue;
        }

        let salt = format!("genre-tracks:{genre_id}");
        let mut rng = SplitMix64::from_seed(&salt, day_bucket);
        rng.shuffle(&mut candidates);

        let limit = target_genre_mix_len(&format!("genre-len:{genre_id}"), day_bucket);
        let picked = spread_tracks(candidates, limit);
        let track_ids: Vec<i64> = picked.into_iter().map(|t| t.id).collect();

        result.push(MixItem {
            id: format!("mix-genre-{genre_id}"),
            kind: "genre".to_string(),
            title: format!("Микс: {genre_name}"),
            subtitle: "Микс по жанру".to_string(),
            genre: Some(genre_name),
            track_ids,
        });
    }

    Ok(result)
}

fn build_artist_fallback_mixes(
    conn: &Connection,
    day_bucket: i64,
    slots: usize,
) -> Result<Vec<MixItem>, rusqlite::Error> {
    if slots == 0 {
        return Ok(Vec::new());
    }

    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, COUNT(DISTINCT t.id) AS cnt
         FROM artists a
         JOIN track_artists ta ON ta.artist_id = a.id
         JOIN tracks t ON t.id = ta.track_id
         WHERE t.available = 1 AND TRIM(a.name) != ''
         GROUP BY a.id, a.name
         ORDER BY cnt DESC, a.id ASC",
    )?;
    let all_artists: Vec<(i64, String, usize)> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? as usize,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if all_artists.is_empty() {
        return Ok(Vec::new());
    }

    let pool_size = all_artists.len().min(all_artists.len().div_ceil(2).max(8));
    let mut pool = all_artists.into_iter().take(pool_size).collect::<Vec<_>>();

    let mut rng_pool = SplitMix64::from_seed("artist-fallback-pool", day_bucket);
    rng_pool.shuffle(&mut pool);
    pool.truncate(slots);

    let mut result = Vec::with_capacity(pool.len());
    for (artist_id, artist_name, _) in pool {
        let mut tracks_stmt = conn.prepare(
            "SELECT DISTINCT t.id, t.artist_id, t.album_id
             FROM tracks t
             JOIN track_artists ta ON ta.track_id = t.id
             WHERE t.available = 1 AND ta.artist_id = ?1
             ORDER BY t.id ASC",
        )?;
        let mut candidates: Vec<CandidateTrack> = tracks_stmt
            .query_map([artist_id], |row| {
                Ok(CandidateTrack {
                    id: row.get(0)?,
                    artist_id: row.get(1)?,
                    album_id: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        if candidates.is_empty() {
            continue;
        }

        let salt = format!("artist-tracks:{artist_id}");
        let mut rng = SplitMix64::from_seed(&salt, day_bucket);
        rng.shuffle(&mut candidates);

        let limit = target_genre_mix_len(&format!("artist-len:{artist_id}"), day_bucket);
        let picked = spread_tracks(candidates, limit);
        let track_ids: Vec<i64> = picked.into_iter().map(|t| t.id).collect();

        result.push(MixItem {
            id: format!("mix-artist-{artist_id}"),
            kind: "genre".to_string(),
            title: format!("Микс: {artist_name}"),
            subtitle: "Микс по исполнителю".to_string(),
            genre: Some(artist_name),
            track_ids,
        });
    }

    Ok(result)
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{
        get_or_create_album, get_or_create_artist, init, record_play_event, upsert_track,
        PlayEvent, TrackRecord,
    };

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn
    }

    fn insert_track(
        conn: &Connection,
        path: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        genres: &[&str],
    ) -> i64 {
        let artist_id = artist
            .and_then(|a| get_or_create_artist(conn, a).unwrap());
        let album_id = album
            .and_then(|al| get_or_create_album(conn, al, artist_id, Some(2024)).unwrap());
        let rec = TrackRecord {
            path: path.to_string(),
            title: title.to_string(),
            artist: artist.map(str::to_string),
            artists: Vec::new(),
            album_artist: artist.map(str::to_string),
            album: album.map(str::to_string),
            year: Some(2024),
            disc_number: Some(1),
            track_number: Some(1),
            format: "flac".to_string(),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 200_000,
            file_size: 20_000_000,
            mtime_ms: 1_700_000_000_000,
            genres: genres.iter().map(|g| g.to_string()).collect(),
        };
        upsert_track(conn, &rec, artist_id, album_id).unwrap().0
    }

    fn seed_rich_library(conn: &Connection) -> Vec<i64> {
        let genres = ["Rock", "Electronic", "Jazz", "Indie", "Ambient"];
        let mut ids = Vec::new();
        for g_idx in 0..genres.len() {
            for album_idx in 0..4 {
                let artist = format!("Artist_{g_idx}_{album_idx}");
                let album = format!("Album_{g_idx}_{album_idx}");
                for t_idx in 0..10 {
                    let path = format!("/music/g{g_idx}/a{album_idx}/t{t_idx}.flac");
                    let title = format!("Track {g_idx}-{album_idx}-{t_idx}");
                    let id = insert_track(
                        conn,
                        &path,
                        &title,
                        Some(&artist),
                        Some(&album),
                        &[genres[g_idx]],
                    );
                    ids.push(id);
                }
            }
        }
        ids
    }

    #[test]
    fn empty_library_returns_no_mixes() {
        let conn = mem_db();
        let mixes = build_mixes_for_buckets(&conn, 20_000, 2_857).unwrap();
        assert!(mixes.is_empty());
    }

    #[test]
    fn daily_and_genre_mixes_update_daily_while_weekly_updates_weekly() {
        let conn = mem_db();
        seed_rich_library(&conn);

        let day1 = build_mixes_for_buckets(&conn, 20_100, 2_871).unwrap();
        let day1_repeat = build_mixes_for_buckets(&conn, 20_100, 2_871).unwrap();
        assert_eq!(day1, day1_repeat, "внутри одного дня миксы детерминированы");
        assert_eq!(day1.len(), 5, "Микс дня + Открытия недели + 3 жанровых микса");

        // Следующий день, но та же неделя.
        let day2 = build_mixes_for_buckets(&conn, 20_101, 2_871).unwrap();
        assert_ne!(
            day1[0].track_ids, day2[0].track_ids,
            "Микс дня должен обновиться на следующий день"
        );
        assert_eq!(
            day1[1].track_ids, day2[1].track_ids,
            "Открытия недели не должны меняться внутри той же недели"
        );
        let genres_day1: Vec<_> = day1[2..].iter().map(|m| (&m.id, &m.track_ids)).collect();
        let genres_day2: Vec<_> = day2[2..].iter().map(|m| (&m.id, &m.track_ids)).collect();
        assert_ne!(
            genres_day1, genres_day2,
            "3 жанровых микса должны обновляться раз в день"
        );

        // Следующая неделя.
        let next_week = build_mixes_for_buckets(&conn, 20_107, 2_872).unwrap();
        assert_ne!(
            day1[1].track_ids, next_week[1].track_ids,
            "Открытия недели должны обновляться на новой неделе"
        );
    }

    #[test]
    fn genre_mixes_respect_25_to_30_length_and_genre_membership() {
        let conn = mem_db();
        seed_rich_library(&conn);

        let mixes = build_mixes_for_buckets(&conn, 20_200, 2_886).unwrap();
        let genre_mixes: Vec<&MixItem> = mixes.iter().filter(|m| m.kind == "genre").collect();
        assert_eq!(genre_mixes.len(), 3);

        for mix in genre_mixes {
            assert!(
                (25..=30).contains(&mix.track_ids.len()),
                "жанровый микс {} должен содержать 25..=30 треков, получено {}",
                mix.title,
                mix.track_ids.len()
            );
            assert_eq!(mix.subtitle, "Микс по жанру");
            let genre_name = mix.genre.as_ref().unwrap();
            for &track_id in &mix.track_ids {
                let matches: i64 = conn
                    .query_row(
                        "SELECT COUNT(*)
                         FROM track_genres tg
                         JOIN genres g ON g.id = tg.genre_id
                         WHERE tg.track_id = ?1 AND g.name = ?2",
                        rusqlite::params![track_id, genre_name],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(matches, 1, "трек #{track_id} должен принадлежать жанру {genre_name}");
            }
        }
    }

    #[test]
    fn daily_mix_is_not_a_single_album_and_uses_play_history() {
        let mut conn = mem_db();
        let ids = seed_rich_library(&conn);

        // Прослушаем 5 треков из жанра Rock (ids[0..5]).
        for &id in &ids[0..5] {
            record_play_event(
                &mut conn,
                PlayEvent {
                    track_id: id,
                    played_at: 1_700_000_000_000,
                    played_ms: 190_000,
                    completed: true,
                },
            )
            .unwrap();
        }

        let mixes = build_mixes_for_buckets(&conn, 20_300, 2_900).unwrap();
        let daily = mixes.iter().find(|m| m.id == "mix-daily").unwrap();
        assert_eq!(daily.track_ids.len(), 30);
        assert_eq!(daily.subtitle, "Частые и похожие треки");

        // Все 5 прослушанных треков должны попасть в «Микс дня».
        for &id in &ids[0..5] {
            assert!(
                daily.track_ids.contains(&id),
                "частый трек #{id} должен быть в Миксе дня"
            );
        }

        // Проверяем разнообразие альбомов: не один альбом!
        let mut album_ids = HashSet::new();
        for &tid in &daily.track_ids {
            let aid: Option<i64> = conn
                .query_row("SELECT album_id FROM tracks WHERE id = ?1", [tid], |r| r.get(0))
                .unwrap();
            album_ids.insert(aid);
        }
        assert!(
            album_ids.len() >= 3,
            "Микс дня должен содержать треки из разных альбомов, получено {}",
            album_ids.len()
        );
    }

    #[test]
    fn weekly_mix_prefers_unplayed_and_stale_tracks() {
        let mut conn = mem_db();
        // 20 треков: 10 прослушанных недавно, 10 непрослушанных.
        let mut played = Vec::new();
        let mut unplayed = Vec::new();
        for i in 0..10 {
            let id = insert_track(
                &conn,
                &format!("/m/played_{i}.flac"),
                &format!("Played {i}"),
                Some(&format!("Artist {i}")),
                Some(&format!("Album P{i}")),
                &["Rock"],
            );
            record_play_event(
                &mut conn,
                PlayEvent {
                    track_id: id,
                    played_at: 1_750_000_000_000 + i as i64 * 1000,
                    played_ms: 200_000,
                    completed: true,
                },
            )
            .unwrap();
            played.push(id);
        }
        for i in 0..10 {
            let id = insert_track(
                &conn,
                &format!("/m/unplayed_{i}.flac"),
                &format!("Unplayed {i}"),
                Some(&format!("Artist U{i}")),
                Some(&format!("Album U{i}")),
                &["Jazz"],
            );
            unplayed.push(id);
        }

        let mixes = build_mixes_for_buckets(&conn, 20_400, 2_914).unwrap();
        let weekly = mixes.iter().find(|m| m.id == "mix-weekly").unwrap();

        // Все 10 непрослушанных треков обязаны войти в «Открытия недели».
        for &id in &unplayed {
            assert!(
                weekly.track_ids.contains(&id),
                "непрослушанный трек #{id} должен попасть в Открытия недели"
            );
        }
        // Поскольку всего 20 треков < 30, остальные 10 добираются из давно слушавшихся.
        assert_eq!(weekly.track_ids.len(), 20);
        for &id in &played {
            assert!(weekly.track_ids.contains(&id));
        }
    }

    #[test]
    fn falls_back_to_artist_mixes_when_library_has_no_genres() {
        let conn = mem_db();
        for a in 0..4 {
            for t in 0..6 {
                insert_track(
                    &conn,
                    &format!("/m/a{a}/t{t}.mp3"),
                    &format!("Song {a}-{t}"),
                    Some(&format!("Band {a}")),
                    Some(&format!("LP {a}")),
                    &[],
                );
            }
        }

        let mixes = build_mixes_for_buckets(&conn, 20_500, 2_928).unwrap();
        let extra: Vec<&MixItem> = mixes.iter().filter(|m| m.kind == "genre").collect();
        assert_eq!(extra.len(), 3);
        for mix in extra {
            assert!(mix.id.starts_with("mix-artist-"));
            assert_eq!(mix.subtitle, "Микс по исполнителю");
            assert_eq!(mix.track_ids.len(), 6);
        }
    }

    #[test]
    fn spread_tracks_never_exceeds_pool_size_or_limit() {
        let pool: Vec<CandidateTrack> = (0..5)
            .map(|i| CandidateTrack {
                id: i,
                artist_id: Some(i),
                album_id: Some(i),
            })
            .collect();
        // Лимит больше размера пула — берём всё без дубликатов.
        let picked = spread_tracks(pool, 30);
        assert_eq!(picked.len(), 5, "spread_tracks берёт min(pool.len, limit)");
        let ids: HashSet<i64> = picked.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), 5, "в выборке нет дубликатов");
    }

    #[test]
    fn genre_mix_with_fewer_tracks_than_limit_adds_no_foreign_tracks() {
        let conn = mem_db();
        // Единственный жанр «Blues» с 8 треками — меньше GENRE_MIN_LEN (25).
        let mut blues_ids = Vec::new();
        for a in 0..2 {
            for t in 0..4 {
                blues_ids.push(insert_track(
                    &conn,
                    &format!("/m/blues/a{a}/t{t}.flac"),
                    &format!("Blues {a}-{t}"),
                    Some(&format!("Bluesman {a}")),
                    Some(&format!("Blues LP {a}")),
                    &["Blues"],
                ));
            }
        }

        let mixes = build_mixes_for_buckets(&conn, 20_600, 2_942).unwrap();
        let genre_kind: Vec<&MixItem> = mixes.iter().filter(|m| m.kind == "genre").collect();
        assert_eq!(
            genre_kind.len(),
            3,
            "1 жанровый микс + 2 фолбэка по исполнителям"
        );

        let blues_mix = genre_kind
            .iter()
            .find(|m| m.genre.as_deref() == Some("Blues"))
            .expect("жанровый микс Blues должен существовать");
        assert!(
            blues_mix.track_ids.len() < GENRE_MIN_LEN,
            "микс короче минимума, потому что в жанре меньше треков: {}",
            blues_mix.track_ids.len()
        );
        assert_eq!(
            blues_mix.track_ids.len(),
            blues_ids.len(),
            "при нехватке треков микс не добирает лишних треков"
        );
        let got: HashSet<i64> = blues_mix.track_ids.iter().copied().collect();
        let expected: HashSet<i64> = blues_ids.iter().copied().collect();
        assert_eq!(got, expected, "в миксе только треки жанра Blues и все они");

        // Фолбэк-слоты заполнены ровно до GENRE_MIX_SLOTS миксами по исполнителям.
        let artist_mixes: Vec<&MixItem> = genre_kind
            .iter()
            .filter(|m| m.id.starts_with("mix-artist-"))
            .copied()
            .collect();
        assert_eq!(artist_mixes.len(), GENRE_MIX_SLOTS - 1);
        for mix in artist_mixes {
            assert_eq!(mix.subtitle, "Микс по исполнителю");
        }
    }

    /// Коллаб-трек: основной артист — «Alpha», в junction ещё и «Beta».
    fn insert_collab_track(conn: &Connection, path: &str, title: &str) -> i64 {
        let rec = TrackRecord {
            path: path.to_string(),
            title: title.to_string(),
            artist: Some("Alpha, Beta".to_string()),
            artists: Vec::new(),
            album_artist: Some("Alpha".to_string()),
            album: Some("Collab Album".to_string()),
            year: Some(2024),
            disc_number: Some(1),
            track_number: Some(1),
            format: "flac".to_string(),
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_ms: 200_000,
            file_size: 20_000_000,
            mtime_ms: 1_700_000_000_000,
            genres: vec!["Rock".to_string()],
        };
        upsert_track(conn, &rec, None, None).unwrap().0
    }

    #[test]
    fn similar_to_preferences_matches_junction_artists_of_seed_tracks() {
        let mut conn = mem_db();
        // Seed: прослушанный коллаб «Alpha, Beta» → seed-артисты Alpha и Beta.
        let collab = insert_collab_track(&conn, "C:/m/collab.flac", "Collab Song");
        record_play_event(
            &mut conn,
            PlayEvent {
                track_id: collab,
                played_at: 1_700_000_000_000,
                played_ms: 190_000,
                completed: true,
            },
        )
        .unwrap();

        // Трек, основной артист которого — Beta (junction-участник seed-коллаба),
        // в другом жанре: совпадение возможно только по исполнителю через junction.
        let beta_track = insert_track(
            &conn,
            "C:/m/beta.flac",
            "Beta Song",
            Some("Beta"),
            Some("Beta Album"),
            &["Jazz"],
        );

        let similar = load_similar_to_preferences(&conn, &HashSet::new()).unwrap();
        let ids: Vec<i64> = similar.iter().map(|c| c.id).collect();
        assert!(
            ids.contains(&beta_track),
            "трек Beta должен матчиться через junction-артиста seed-коллаба"
        );
        assert!(ids.contains(&collab), "сам seed-трек тоже кандидат");
    }

    #[test]
    fn artist_fallback_mixes_collect_junction_tracks_of_collab_artists() {
        let conn = mem_db();
        insert_collab_track(&conn, "C:/m/collab.flac", "Collab Song");
        let beta_track = insert_track(
            &conn,
            "C:/m/beta.flac",
            "Beta Song",
            Some("Beta"),
            Some("Beta Album"),
            &["Jazz"],
        );
        let beta_id = get_or_create_artist(&conn, "Beta").unwrap().unwrap();

        let mixes = build_artist_fallback_mixes(&conn, 20_300, 4).unwrap();
        let beta_mix = mixes.iter().find(|m| m.id == format!("mix-artist-{beta_id}"));
        let beta_mix = beta_mix.expect("микс по Beta должен существовать");
        assert!(
            beta_mix.track_ids.contains(&beta_track),
            "собственный трек Beta в его миксе"
        );
        // Коллаб-трек приписан Beta через junction, а не только Alpha.
        let collab: i64 = conn
            .query_row(
                "SELECT id FROM tracks WHERE title = 'Collab Song'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            beta_mix.track_ids.contains(&collab),
            "коллаб-трек должен попасть в микс Beta через junction"
        );
    }
}

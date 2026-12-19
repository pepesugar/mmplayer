import { isRealAlbumCoverUrl } from "$lib/theme/coverAccent";
import type {
  Album,
  Artist,
  ArtistRef,
  AudioFormat,
  Mix,
  MixItem,
  Track,
  TrackItem,
} from "$lib/types";

const PALETTE: ReadonlyArray<{ c1: string; c2: string; accent: string }> = [
  { c1: "#3d1c1c", c2: "#141418", accent: "#D85C5C" },
  { c1: "#3e2b14", c2: "#15110c", accent: "#D99B26" },
  { c1: "#1a3444", c2: "#0e1a24", accent: "#4A8FD6" },
  { c1: "#1d3c2d", c2: "#0e1d16", accent: "#4EA16C" },
  { c1: "#3c2434", c2: "#191018", accent: "#A864B8" },
  { c1: "#1a2744", c2: "#0b1121", accent: "#5C6BC0" },
  { c1: "#263b38", c2: "#121d1c", accent: "#3D9A91" },
  { c1: "#42221a", c2: "#17111a", accent: "#D96B43" },
];

function stableHash(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h);
}

function getMonogram(label: string): string {
  const words = label
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (words.length === 0) return "♪";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return `${words[0][0] ?? ""}${words[1][0] ?? ""}`.toUpperCase();
}

/// Публичный URL процедурной обложки-заглушки — для fallback-действия `coverFallback`
/// при ошибках загрузки реальных обложек.
export function proceduralCoverUrl(label: string, key?: string): string {
  return makeProceduralCover(key ?? `fallback:${label.toLowerCase()}`, label).coverUrl;
}

/// Фирменная M3-обложка системного плейлиста «Избранное» (градиент + сердце).
export function makeFavoritesCover(): { coverUrl: string; accentColor: string } {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400"><defs><linearGradient id="fg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#6B2145"/><stop offset="52%" stop-color="#35162E"/><stop offset="100%" stop-color="#14111A"/></linearGradient><radialGradient id="glow" cx="50%" cy="46%" r="50%"><stop offset="0%" stop-color="#F06292" stop-opacity="0.38"/><stop offset="100%" stop-color="#F06292" stop-opacity="0"/></radialGradient></defs><rect width="400" height="400" fill="url(#fg)"/><circle cx="200" cy="188" r="155" fill="url(#glow)"/><circle cx="320" cy="86" r="110" fill="#E91E63" fill-opacity="0.16"/><circle cx="80" cy="330" r="130" fill="#9C27B0" fill-opacity="0.14"/><path d="M200 286c-3.5 0-7-1.2-9.8-3.6-10.3-8.9-20.1-17.2-28.7-24.6C125.7 227 98 203.2 98 164.5 98 134.1 121.6 111 151.4 111c17.9 0 35.1 8.5 48.6 22.8C213.5 119.5 230.7 111 248.6 111 278.4 111 302 134.1 302 164.5c0 38.7-27.7 62.5-63.5 93.3-8.6 7.4-18.4 15.7-28.7 24.6-2.8 2.4-6.3 3.6-9.8 3.6z" fill="#FF80AB" fill-opacity="0.95"/></svg>`;
  return {
    coverUrl: `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`,
    accentColor: "#E06394",
  };
}

function makeProceduralCover(
  key: string,
  label: string,
  badge?: string
): {
  coverUrl: string;
  accentColor: string;
} {  const hash = stableHash(key);
  const colors = PALETTE[hash % PALETTE.length];
  const secondary = PALETTE[(hash + 3) % PALETTE.length];
  const variant = hash % 3;

  const geometry =
    variant === 0
      ? `<circle cx="315" cy="95" r="165" fill="${colors.accent}" fill-opacity="0.34"/><circle cx="70" cy="340" r="185" fill="${secondary.accent}" fill-opacity="0.22"/><circle cx="200" cy="200" r="115" fill="none" stroke="#ffffff" stroke-opacity="0.09" stroke-width="1.5"/>`
      : variant === 1
        ? `<path d="M-20 250 Q110 155 220 235 T430 190 L430 420 L-20 420 Z" fill="${colors.accent}" fill-opacity="0.28"/><path d="M-20 315 Q140 245 260 310 T430 275 L430 420 L-20 420 Z" fill="${secondary.accent}" fill-opacity="0.2"/><circle cx="95" cy="95" r="110" fill="${colors.accent}" fill-opacity="0.2"/>`
        : `<rect x="195" y="-35" width="240" height="240" rx="56" transform="rotate(18 315 85)" fill="${colors.accent}" fill-opacity="0.28"/><circle cx="115" cy="295" r="155" fill="${secondary.accent}" fill-opacity="0.24"/><rect x="42" y="42" width="110" height="110" rx="28" fill="#ffffff" fill-opacity="0.06"/>`;

  const cornerTag = badge
    ? `<rect x="24" y="24" width="${Math.min(220, badge.length * 13 + 32)}" height="36" rx="18" fill="#000000" fill-opacity="0.28"/><text x="40" y="47" font-family="Segoe UI, sans-serif" font-size="15" font-weight="600" fill="#ffffff" fill-opacity="0.92" letter-spacing="0.8">${badge}</text>`
    : `<text x="28" y="50" font-family="Segoe UI, sans-serif" font-size="16" font-weight="600" fill="#ffffff" fill-opacity="0.34" letter-spacing="1.2">${getMonogram(label)}</text>`;

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="${colors.c1}"/><stop offset="55%" stop-color="${colors.c2}"/><stop offset="100%" stop-color="#0d0f12"/></linearGradient></defs><rect width="400" height="400" fill="url(#g)"/>${geometry}${cornerTag}</svg>`;
  return {
    coverUrl: `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`,
    accentColor: colors.accent,
  };
}

function normalizeFormat(fmt: string): AudioFormat {
  const lower = fmt.toLowerCase();
  if (lower === "flac" || lower === "mp3" || lower === "opus" || lower === "ogg") {
    return lower;
  }
  return "mp3";
}

export interface BuiltLibrary {
  tracks: Track[];
  albums: Album[];
  artists: Artist[];
  mixes: Mix[];
}

/**
 * Converts a backend cover cache path into a displayable cover URL.
 * The path is passed through as-is: the backend contract guarantees it always
 * points inside app_data_dir()/covers.
 */
export type CoverUrlResolver = (path: string) => string | null;

/**
 * Builds rich UI entities (Track, Album, Artist, Mix) from flat SQLite TrackItem rows
 * returned by the Rust indexer (`list_tracks`).
 *
 * When `coverUrlResolver` is provided, the first non-empty `TrackItem.coverPath`
 * of an album (input order wins) is resolved into the album cover URL and shared
 * by every track of the album. Artists and mixes always stay procedural; a
 * missing cover path, an absent resolver, or a null result falls back to the
 * procedural SVG stub.
 */
export function buildLibraryFromTrackItems(
  items: TrackItem[],
  favoriteTrackIds: ReadonlySet<number> = new Set(),
  favoriteAlbumIds: ReadonlySet<number> = new Set(),
  coverUrlResolver?: CoverUrlResolver | null
): BuiltLibrary {
  const availableItems = items.filter((t) => t.available);

  const artistIdByKey = new Map<string, number>();
  const artistMap = new Map<
    number,
    {
      id: number;
      name: string;
      coverUrl: string;
      accentColor: string;
      albumIds: Set<number>;
      trackCount: number;
    }
  >();

  const albumIdByKey = new Map<string, number>();
  const albumMap = new Map<number, Album>();
  /** Album ids whose cover has already been decided from a track coverPath (first input wins). */
  const albumCoverDecided = new Set<number>();
  /** Упорядоченный union исполнителей треков каждого альбома (для display-имени). */
  const albumArtistNamesByAlbum = new Map<number, string[]>();
  /** Упорядоченный union исполнителей альбома в виде ссылок на сущности (для ArtistLinks). */
  const albumArtistRefsByAlbum = new Map<number, ArtistRef[]>();

  let nextArtistId = 1;
  let nextAlbumId = 1;

  /** Возвращает сущность исполнителя по имени, создавая её при первом упоминании. */
  const ensureArtist = (rawName: string): { id: number; name: string } => {
    const name = rawName.trim();
    const key = name.toLowerCase();
    let artistId = artistIdByKey.get(key);
    if (artistId === undefined) {
      artistId = nextArtistId++;
      artistIdByKey.set(key, artistId);
      const art = makeProceduralCover(`artist:${key}`, name);
      artistMap.set(artistId, {
        id: artistId,
        name,
        coverUrl: art.coverUrl,
        accentColor: art.accentColor,
        albumIds: new Set(),
        trackCount: 0,
      });
    }
    return { id: artistId, name: artistMap.get(artistId)!.name };
  };

  const tracks: Track[] = availableItems.map((item, idx) => {
    // Исходная строка тега — для отображения на строке трека (полная,
    // включая всех участников коллаборации).
    const artistDisplay = item.artistName.trim() || "Неизвестный исполнитель";
    const albumTitle = item.albumTitle.trim() || "Без альбома";

    // Артисты трека по junction `track_artists` (position 0 = основной);
    // fallback — строка тега (моки, старый бэкенд). Сущность исполнителя
    // создаётся по ОСНОВНОМУ артисту, а не по «склеенной» строке.
    const trackArtistNames = item.artists?.length ? item.artists : [artistDisplay];
    const artistName = trackArtistNames[0].trim() || artistDisplay;
    const primary = ensureArtist(artistName);
    const artistId = primary.id;
    const artistKey = artistName.toLowerCase();

    // Исполнитель альбома (из БД — albums.artist_id) может отличаться от
    // исполнителя трека (feat./сборники): для него нужна собственная сущность.
    const albumArtistName = item.albumArtistName?.trim() || artistName;
    const albumArtist = ensureArtist(albumArtistName);
    const albumArtistId = albumArtist.id;
    const albumArtistKey = albumArtistName.toLowerCase();

    // Группировка альбомов: DB albumId (стабильная идентичность альбома,
    // независимо от исполнителей треков); без него — прежний ключ.
    const albumKey =
      item.albumId !== null && item.albumId !== undefined
        ? `db:${item.albumId}`
        : `${albumArtistKey}::${albumTitle.toLowerCase()}`;
    let albumId = albumIdByKey.get(albumKey);
    if (albumId === undefined) {
      albumId = nextAlbumId++;
      albumIdByKey.set(albumKey, albumId);
      const art = makeProceduralCover(`album:${albumKey}`, albumTitle);
      // Use track id ordering as recency proxy until added_at is returned by list_tracks
      const syntheticIso = new Date(Date.UTC(2026, 0, 1) + item.id * 1000).toISOString();
      albumMap.set(albumId, {
        id: albumId,
        dbAlbumId: item.albumId ?? null,
        title: albumTitle,
        artistId: albumArtistId,
        artistName: albumArtistName,
        year: item.year,
        coverUrl: art.coverUrl,
        accentColor: art.accentColor,
        trackCount: 0,
        totalDurationMs: 0,
        isFavorite:
          item.albumId !== null && item.albumId !== undefined
            ? favoriteAlbumIds.has(item.albumId)
            : favoriteAlbumIds.has(albumId),
        addedAt: syntheticIso,
      });
      artistMap.get(albumArtistId)!.albumIds.add(albumId);
    }

    const artistEntry = artistMap.get(artistId)!;
    artistEntry.albumIds.add(albumId);
    artistEntry.trackCount += 1;

    // Ссылки на всех артистов трека из junction `track_artists` (коллаборации):
    // каждый участник получает собственную сущность и ссылку на альбом,
    // чтобы совместные треки и альбомы были видны у всех артистов.
    // Основной артист (position 0) уже зарегистрирован и посчитан выше —
    // в refs он попадает первым, но повторно не учитывается.
    const countedArtistKeys = new Set<string>();
    const trackArtistRefs: ArtistRef[] = [];
    for (const rawName of trackArtistNames) {
      const name = rawName.trim();
      if (!name) continue;
      const otherKey = name.toLowerCase();
      if (countedArtistKeys.has(otherKey)) continue;
      countedArtistKeys.add(otherKey);
      const ref = ensureArtist(name);
      trackArtistRefs.push(ref);
      if (otherKey !== artistKey) {
        const otherEntry = artistMap.get(ref.id)!;
        otherEntry.albumIds.add(albumId);
        otherEntry.trackCount += 1;
      }
    }
    // При пустом списке (после trim) — fallback на primary.
    const trackArtists = trackArtistRefs.length ? trackArtistRefs : [primary];

    // Union исполнителей альбома: приоритет — точный список из БД
    // (albums.album_artists, порядок тега ALBUMARTIST). Items без него
    // (моки/старый бэкенд) не расширяют display-имя альбома: у альбома с
    // гостевыми треками (feat./сборники) исполнителем остаётся primary.
    if (item.albumArtists?.length) {
      const albumNames = albumArtistNamesByAlbum.get(albumId) ?? [];
      const albumRefs = albumArtistRefsByAlbum.get(albumId) ?? [];
      for (const rawName of item.albumArtists) {
        const name = rawName.trim();
        if (!name) continue;
        if (
          !albumNames.some((existing) => existing.toLowerCase() === name.toLowerCase())
        ) {
          albumNames.push(name);
          albumRefs.push(ensureArtist(name));
        }
      }
      albumArtistNamesByAlbum.set(albumId, albumNames);
      albumArtistRefsByAlbum.set(albumId, albumRefs);
    }

    const albumEntry = albumMap.get(albumId)!;
    albumEntry.trackCount += 1;
    albumEntry.totalDurationMs += item.durationMs;
    if (albumEntry.year === null && item.year !== null) {
      albumEntry.year = item.year;
    }
    const trackIso = new Date(Date.UTC(2026, 0, 1) + item.id * 1000).toISOString();
    if (trackIso > albumEntry.addedAt) {
      albumEntry.addedAt = trackIso;
    }

    const coverPath = item.coverPath;
    if (!albumCoverDecided.has(albumId) && coverPath) {
      albumCoverDecided.add(albumId);
      const resolvedUrl = coverUrlResolver ? coverUrlResolver(coverPath) : null;
      if (resolvedUrl !== null) {
        albumEntry.coverUrl = resolvedUrl;
      }
    }

    return {
      id: item.id,
      path: item.path,
      title: item.title.trim() || item.path.split(/[\\/]/).pop() || `Трек #${item.id}`,
      artistId,
      artistName: artistDisplay,
      artists: trackArtists,
      albumId,
      albumTitle,
      albumCoverUrl: albumEntry.coverUrl,
      albumAccentColor: albumEntry.accentColor,
      genre: (item.genres ?? []).join(", "),
      genres: item.genres ?? [],
      year: item.year,
      discNumber: item.discNumber ?? 1,
      trackNumber: item.trackNumber ?? idx + 1,
      durationMs: item.durationMs,
      format: normalizeFormat(item.format),
      sampleRate: item.sampleRate ?? null,
      bitDepth: item.bitDepth ?? null,
      channels: item.channels ?? null,
      bitrateKbps:
        item.fileSize > 0 && item.durationMs > 0
          ? Math.round((item.fileSize * 8) / item.durationMs)
          : null,
      playCount: 0,
      isFavorite: favoriteTrackIds.has(item.id),
      addedAt: trackIso,
    };
  });

  // A track may be built before a later sibling delivers the winning coverPath
  // of its album — re-sync every track cover with the final album cover.
  for (const track of tracks) {
    const album = albumMap.get(track.albumId);
    if (album !== undefined) {
      track.albumCoverUrl = album.coverUrl;
    }
  }

  // Совместный альбом отображает всех своих исполнителей (union по junction
  // track_artists); сольный альбом сохраняет имя основного исполнителя.
  // artistId остаётся привязан к primary-сущности (группировка/переход к артисту).
  for (const album of albumMap.values()) {
    const names = albumArtistNamesByAlbum.get(album.id);
    const refs = albumArtistRefsByAlbum.get(album.id);
    if (names && names.length > 1) {
      album.artistName = names.join(", ");
    }
    if (refs && refs.length > 1) {
      album.artists = refs;
    }
  }

  const artists: Artist[] = Array.from(artistMap.values()).map((a) => ({
    id: a.id,
    name: a.name,
    avatarUrl: a.coverUrl,
    accentColor: a.accentColor,
    albumCount: a.albumIds.size,
    trackCount: a.trackCount,
    albumIds: Array.from(a.albumIds),
  }));

  const albums: Album[] = Array.from(albumMap.values());

  const mixes = buildDynamicMixes(tracks, artists);

  return { tracks, albums, artists, mixes };
}

/**
 * Collects up to `maxCovers` unique real track cover URLs (ignoring missing
 * covers and procedural SVG stubs) in playlist/mix track order.
 */
export function collectCollageCovers(
  trackIds: readonly number[],
  trackById: ReadonlyMap<number, Track>,
  maxCovers = 4
): string[] {
  if (maxCovers <= 0 || trackIds.length === 0) return [];
  const covers: string[] = [];
  const seen = new Set<string>();
  for (const id of trackIds) {
    const track = trackById.get(id);
    if (!track || !isRealAlbumCoverUrl(track.albumCoverUrl)) continue;
    if (seen.has(track.albumCoverUrl)) continue;
    seen.add(track.albumCoverUrl);
    covers.push(track.albumCoverUrl);
    if (covers.length >= maxCovers) break;
  }
  return covers;
}

/**
 * Resolves playlist cover art (up to 4 unique real track covers for a 2×2 collage,
 * single coverUrl fallback, and accent color) from the playlist's ordered tracks.
 */
export function resolvePlaylistCover(
  playlistKey: string,
  playlistName: string,
  trackIds: readonly number[],
  trackById: ReadonlyMap<number, Track>
): { coverUrl: string; coverUrls: string[]; accentColor: string } {
  const coverUrls = collectCollageCovers(trackIds, trackById, 4);
  const firstTrack =
    trackIds.length > 0 ? trackById.get(trackIds[0]) : undefined;
  const firstCoveredTrack = trackIds
    .map((id) => trackById.get(id))
    .find((t) => t && isRealAlbumCoverUrl(t.albumCoverUrl));

  return {
    coverUrls,
    coverUrl:
      coverUrls[0] ??
      firstTrack?.albumCoverUrl ??
      proceduralCoverUrl(playlistName, `playlist:${playlistKey}`),
    accentColor:
      firstCoveredTrack?.albumAccentColor ??
      firstTrack?.albumAccentColor ??
      "#8C7AE6",
  };
}

function makeMixFallbackArt(item: Pick<MixItem, "id" | "kind" | "title" | "genre">): {
  coverUrl: string;
  accentColor: string;
} {
  if (item.kind === "daily") {
    return makeProceduralCover("mix:daily", "ДЕНЬ", "МИКС ДНЯ");
  }
  if (item.kind === "weekly") {
    return makeProceduralCover("mix:weekly", "NEW", "ОТКРЫТИЯ");
  }
  const label = item.genre?.trim() || item.title;
  return makeProceduralCover(`mix:${item.id}`, label);
}

/**
 * Maps backend `MixItem[]` (from Rust `get_mixes`) into UI `Mix[]`,
 * building collage covers from the first 4 unique real album covers in each mix.
 */
export function mapMixItemsToMixes(
  items: readonly MixItem[],
  tracks: readonly Track[]
): Mix[] {
  const trackById = new Map<number, Track>(tracks.map((t) => [t.id, t]));
  return items.map((item) => {
    const coverUrls = collectCollageCovers(item.trackIds, trackById, 4);
    const fallback = makeMixFallbackArt(item);
    const firstCoveredTrack = item.trackIds
      .map((id) => trackById.get(id))
      .find((t) => t && isRealAlbumCoverUrl(t.albumCoverUrl));

    return {
      id: item.id,
      kind: item.kind,
      title: item.title,
      subtitle: item.subtitle,
      genre: item.genre,
      coverUrl: coverUrls[0] ?? fallback.coverUrl,
      coverUrls,
      accentColor: firstCoveredTrack?.albumAccentColor ?? fallback.accentColor,
      trackIds: item.trackIds,
      isFavorite: false,
    };
  });
}

function buildDynamicMixes(tracks: Track[], artists: Artist[]): Mix[] {
  if (tracks.length === 0) return [];

  const trackById = new Map<number, Track>(tracks.map((t) => [t.id, t]));
  const allIds = tracks.map((t) => t.id);
  const dailyFallback = makeProceduralCover("mix:daily", "ДЕНЬ", "МИКС ДНЯ");
  const weeklyFallback = makeProceduralCover("mix:weekly", "NEW", "ОТКРЫТИЯ");

  const dailyTrackIds = allIds.slice(0, 30);
  const weeklyTrackIds = [...allIds].reverse().slice(0, 30);
  const dailyCovers = collectCollageCovers(dailyTrackIds, trackById, 4);
  const weeklyCovers = collectCollageCovers(weeklyTrackIds, trackById, 4);

  const mixes: Mix[] = [
    {
      id: "mix-daily",
      kind: "daily",
      title: "Микс дня",
      subtitle: "Подборка из вашей фонотеки",
      genre: null,
      coverUrl: dailyCovers[0] ?? dailyFallback.coverUrl,
      coverUrls: dailyCovers,
      accentColor: dailyFallback.accentColor,
      trackIds: dailyTrackIds,
      isFavorite: false,
    },
    {
      id: "mix-weekly",
      kind: "weekly",
      title: "Открытия недели",
      subtitle: "Непрослушанные и забытые треки",
      genre: null,
      coverUrl: weeklyCovers[0] ?? weeklyFallback.coverUrl,
      coverUrls: weeklyCovers,
      accentColor: weeklyFallback.accentColor,
      trackIds: weeklyTrackIds,
      isFavorite: false,
    },
  ];

  // Fallback mixes in non-Tauri / unit-test mode
  const topArtists = [...artists]
    .sort((a, b) => b.trackCount - a.trackCount)
    .slice(0, 3);

  for (const artist of topArtists) {
    const artistTrackIds = tracks
      .filter((t) => t.artistId === artist.id)
      .map((t) => t.id)
      .slice(0, 30);
    const artistCovers = collectCollageCovers(artistTrackIds, trackById, 4);
    mixes.push({
      id: `mix-artist-${artist.id}`,
      kind: "genre",
      title: `Микс: ${artist.name}`,
      subtitle: "Микс по исполнителю",
      genre: artist.name,
      coverUrl: artistCovers[0] ?? artist.avatarUrl,
      coverUrls: artistCovers,
      accentColor: artist.accentColor,
      trackIds: artistTrackIds,
      isFavorite: false,
    });
  }

  return mixes;
}

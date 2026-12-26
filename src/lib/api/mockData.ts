import type {
  Album,
  Artist,
  MediaFolder,
  Mix,
  Playlist,
  Track,
  TrackLyrics,
} from "$lib/types";

/**
 * Generates an inline SVG data URI cover art so the UI works 100% offline
 * with rich visual placeholders before real embedded album art is indexed.
 */
function makeCoverSvg(
  c1: string,
  c2: string,
  accent: string,
  monogram: string,
  shape: "circles" | "waves" | "grid" | "vinyl" = "circles"
): string {
  const deco =
    shape === "circles"
      ? `<circle cx="315" cy="95" r="165" fill="${accent}" fill-opacity="0.34"/><circle cx="75" cy="335" r="180" fill="${c1}" fill-opacity="0.5"/><circle cx="200" cy="200" r="112" fill="none" stroke="#ffffff" stroke-opacity="0.09" stroke-width="1.5"/>`
      : shape === "waves"
        ? `<path d="M-20 245 Q110 160 220 235 T430 190 L430 420 L-20 420 Z" fill="${accent}" fill-opacity="0.3"/><path d="M-20 315 Q140 245 260 310 T430 275 L430 420 L-20 420 Z" fill="${c2}" fill-opacity="0.55"/><circle cx="95" cy="95" r="105" fill="${accent}" fill-opacity="0.18"/>`
        : shape === "grid"
          ? `<rect x="190" y="-30" width="235" height="235" rx="52" transform="rotate(16 305 90)" fill="${accent}" fill-opacity="0.28"/><rect x="36" y="195" width="165" height="165" rx="36" fill="${c2}" fill-opacity="0.45"/><rect x="44" y="44" width="108" height="108" rx="26" fill="#ffffff" fill-opacity="0.06"/>`
          : `<circle cx="215" cy="195" r="150" fill="none" stroke="${accent}" stroke-opacity="0.26" stroke-width="28"/><circle cx="215" cy="195" r="64" fill="${accent}" fill-opacity="0.32"/><circle cx="80" cy="340" r="130" fill="${c1}" fill-opacity="0.4"/>`;

  const tagWidth = Math.min(180, monogram.length * 13 + 32);
  const cornerBadge = `<rect x="24" y="24" width="${tagWidth}" height="34" rx="17" fill="#000000" fill-opacity="0.28"/><text x="40" y="46" font-family="Segoe UI, sans-serif" font-size="14" font-weight="600" fill="#ffffff" fill-opacity="0.88" letter-spacing="1">${monogram}</text>`;

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="${c1}"/><stop offset="60%" stop-color="${c2}"/><stop offset="100%" stop-color="#0d0f12"/></linearGradient></defs><rect width="400" height="400" fill="url(#g)"/>${deco}${cornerBadge}</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

export const INITIAL_ARTISTS: Artist[] = [
  {
    id: 1,
    name: "Кино",
    avatarUrl: makeCoverSvg("#2c2f3a", "#14161d", "#e57373", "КН", "vinyl"),
    accentColor: "#D85C5C",
    albumCount: 2,
    trackCount: 6,
  },
  {
    id: 2,
    name: "Daft Punk",
    avatarUrl: makeCoverSvg("#3a2a12", "#141008", "#ffb74d", "DP", "grid"),
    accentColor: "#D99B26",
    albumCount: 2,
    trackCount: 5,
  },
  {
    id: 3,
    name: "Radiohead",
    avatarUrl: makeCoverSvg("#1a3242", "#0c1720", "#64b5f6", "RH", "waves"),
    accentColor: "#4A8FD6",
    albumCount: 2,
    trackCount: 5,
  },
  {
    id: 4,
    name: "Nujabes",
    avatarUrl: makeCoverSvg("#1f3a2c", "#0f1e16", "#81c784", "NJ", "circles"),
    accentColor: "#4EA16C",
    albumCount: 1,
    trackCount: 4,
  },
  {
    id: 5,
    name: "Boards of Canada",
    avatarUrl: makeCoverSvg("#3c2434", "#191018", "#ce93d8", "BC", "waves"),
    accentColor: "#A864B8",
    albumCount: 1,
    trackCount: 4,
  },
  {
    id: 6,
    name: "Miles Davis",
    avatarUrl: makeCoverSvg("#1a2942", "#0b1220", "#5c6bc0", "MD", "vinyl"),
    accentColor: "#5C6BC0",
    albumCount: 1,
    trackCount: 3,
  },
  {
    id: 7,
    name: "Massive Attack",
    avatarUrl: makeCoverSvg("#3b1e24", "#170b0e", "#ef5350", "MA", "grid"),
    accentColor: "#C84B59",
    albumCount: 1,
    trackCount: 3,
  },
];

export const INITIAL_ALBUMS: Album[] = [
  {
    id: 101,
    title: "Группа крови",
    artistId: 1,
    artistName: "Кино",
    year: 1988,
    coverUrl: makeCoverSvg("#3d1c1c", "#141418", "#ef5350", "ГК", "grid"),
    accentColor: "#D85C5C",
    trackCount: 3,
    totalDurationMs: 794000,
    isFavorite: true,
    addedAt: "2026-11-27T18:00:00.000Z",
  },
  {
    id: 102,
    title: "Звезда по имени Солнце",
    artistId: 1,
    artistName: "Кино",
    year: 1989,
    coverUrl: makeCoverSvg("#2d2618", "#11100e", "#ffca28", "ЗС", "circles"),
    accentColor: "#C89B2B",
    trackCount: 3,
    totalDurationMs: 716000,
    isFavorite: false,
    addedAt: "2026-11-26T15:30:00.000Z",
  },
  {
    id: 103,
    title: "Random Access Memories",
    artistId: 2,
    artistName: "Daft Punk",
    year: 2013,
    coverUrl: makeCoverSvg("#3e2b14", "#15110c", "#ffb74d", "RAM", "vinyl"),
    accentColor: "#D99B26",
    trackCount: 3,
    totalDurationMs: 1022000,
    isFavorite: true,
    addedAt: "2026-11-25T20:10:00.000Z",
  },
  {
    id: 104,
    title: "Discovery",
    artistId: 2,
    artistName: "Daft Punk",
    year: 2001,
    coverUrl: makeCoverSvg("#1f2e4d", "#111426", "#7986cb", "DSC", "waves"),
    accentColor: "#5C74D6",
    trackCount: 2,
    totalDurationMs: 562000,
    isFavorite: false,
    addedAt: "2026-11-24T12:00:00.000Z",
  },
  {
    id: 105,
    title: "In Rainbows",
    artistId: 3,
    artistName: "Radiohead",
    year: 2007,
    coverUrl: makeCoverSvg("#42221a", "#17111a", "#ff8a65", "IR", "waves"),
    accentColor: "#D96B43",
    trackCount: 3,
    totalDurationMs: 769000,
    isFavorite: true,
    addedAt: "2026-11-23T19:40:00.000Z",
  },
  {
    id: 106,
    title: "OK Computer",
    artistId: 3,
    artistName: "Radiohead",
    year: 1997,
    coverUrl: makeCoverSvg("#1a3444", "#0e1a24", "#64b5f6", "OKC", "grid"),
    accentColor: "#4A8FD6",
    trackCount: 2,
    totalDurationMs: 653000,
    isFavorite: false,
    addedAt: "2026-11-22T14:20:00.000Z",
  },
  {
    id: 107,
    title: "Modal Soul",
    artistId: 4,
    artistName: "Nujabes",
    year: 2005,
    coverUrl: makeCoverSvg("#1d3c2d", "#0e1d16", "#81c784", "MS", "circles"),
    accentColor: "#4EA16C",
    trackCount: 4,
    totalDurationMs: 1040000,
    isFavorite: true,
    addedAt: "2026-11-21T09:15:00.000Z",
  },
  {
    id: 108,
    title: "Music Has the Right to Children",
    artistId: 5,
    artistName: "Boards of Canada",
    year: 1998,
    coverUrl: makeCoverSvg("#263b38", "#121d1c", "#4db6ac", "MHR", "waves"),
    accentColor: "#3D9A91",
    trackCount: 4,
    totalDurationMs: 938000,
    isFavorite: false,
    addedAt: "2026-11-20T22:00:00.000Z",
  },
  {
    id: 109,
    title: "Kind of Blue",
    artistId: 6,
    artistName: "Miles Davis",
    year: 1959,
    coverUrl: makeCoverSvg("#1a2744", "#0b1121", "#5c6bc0", "KOB", "vinyl"),
    accentColor: "#5C6BC0",
    trackCount: 3,
    totalDurationMs: 1475000,
    isFavorite: false,
    addedAt: "2026-11-19T17:00:00.000Z",
  },
  {
    id: 110,
    title: "Mezzanine",
    artistId: 7,
    artistName: "Massive Attack",
    year: 1998,
    coverUrl: makeCoverSvg("#391e26", "#140b0e", "#e57373", "MZN", "grid"),
    accentColor: "#C84B59",
    trackCount: 3,
    totalDurationMs: 1012000,
    isFavorite: true,
    addedAt: "2026-11-18T11:30:00.000Z",
  },
];

const albumById = new Map(INITIAL_ALBUMS.map((a) => [a.id, a]));

function makeTrack(
  id: number,
  albumId: number,
  trackNumber: number,
  title: string,
  genre: string,
  durationMs: number,
  format: Track["format"],
  playCount: number,
  isFavorite: boolean
): Track {
  const album = albumById.get(albumId)!;
  return {
    id,
    title,
    artistId: album.artistId,
    artistName: album.artistName,
    albumId: album.id,
    albumTitle: album.title,
    albumCoverUrl: album.coverUrl,
    albumAccentColor: album.accentColor,
    genre,
    genres: genre ? [genre] : [],
    year: album.year,
    discNumber: 1,
    trackNumber,
    durationMs,
    format,
    playCount,
    isFavorite,
    addedAt: album.addedAt,
  };
}

export const INITIAL_TRACKS: Track[] = [
  // Группа крови
  makeTrack(1, 101, 1, "Группа крови", "Рок", 285000, "flac", 24, true),
  makeTrack(2, 101, 2, "Закрой за мной дверь, я ухожу", "Рок", 256000, "flac", 18, true),
  makeTrack(3, 101, 3, "Спокойная ночь", "Рок", 253000, "flac", 15, false),
  // Звезда по имени Солнце
  makeTrack(4, 102, 1, "Песня без слов", "Рок", 306000, "flac", 12, false),
  makeTrack(5, 102, 2, "Звезда по имени Солнце", "Рок", 225000, "flac", 31, true),
  makeTrack(6, 102, 3, "Пачка сигарет", "Рок", 185000, "flac", 20, true),
  // Random Access Memories
  makeTrack(7, 103, 1, "Give Life Back to Music", "Электроника", 275000, "flac", 19, false),
  makeTrack(8, 103, 2, "Instant Crush", "Электроника", 337000, "flac", 27, true),
  makeTrack(9, 103, 3, "Contact", "Электроника", 410000, "flac", 9, false),
  // Discovery
  makeTrack(10, 104, 1, "One More Time", "Электроника", 320000, "mp3", 14, true),
  makeTrack(11, 104, 2, "Digital Love", "Электроника", 242000, "mp3", 0, false),
  // In Rainbows
  makeTrack(12, 105, 1, "15 Step", "Инди-рок", 237000, "flac", 16, false),
  makeTrack(13, 105, 2, "Weird Fishes / Arpeggi", "Инди-рок", 318000, "flac", 29, true),
  makeTrack(14, 105, 3, "Reckoner", "Инди-рок", 214000, "flac", 11, true),
  // OK Computer
  makeTrack(15, 106, 1, "Paranoid Android", "Инди-рок", 383000, "flac", 22, true),
  makeTrack(16, 106, 2, "No Surprises", "Инди-рок", 270000, "flac", 0, false),
  // Modal Soul
  makeTrack(17, 107, 1, "Feather", "Хип-хоп", 175000, "opus", 34, true),
  makeTrack(18, 107, 2, "Ordinary Joe", "Хип-хоп", 307000, "opus", 8, false),
  makeTrack(19, 107, 3, "Reflection Eternal", "Хип-хоп", 257000, "opus", 21, true),
  makeTrack(20, 107, 4, "Luv(sic.) pt3", "Хип-хоп", 301000, "opus", 0, false),
  // Music Has the Right to Children
  makeTrack(21, 108, 1, "Roygbiv", "Электроника", 151000, "ogg", 17, true),
  makeTrack(22, 108, 2, "Turquoise Hexagon Sun", "Электроника", 307000, "ogg", 6, false),
  makeTrack(23, 108, 3, "Olson", "Электроника", 91000, "ogg", 0, false),
  makeTrack(24, 108, 4, "Happy Cycling", "Электроника", 389000, "ogg", 4, false),
  // Kind of Blue
  makeTrack(25, 109, 1, "So What", "Джаз", 562000, "flac", 13, true),
  makeTrack(26, 109, 2, "Blue in Green", "Джаз", 337000, "flac", 0, false),
  makeTrack(27, 109, 3, "Flamenco Sketches", "Джаз", 576000, "flac", 5, false),
  // Mezzanine
  makeTrack(28, 110, 1, "Angel", "Трип-хоп", 379000, "flac", 25, true),
  makeTrack(29, 110, 2, "Teardrop", "Трип-хоп", 329000, "flac", 30, true),
  makeTrack(30, 110, 3, "Inertia Creeps", "Трип-хоп", 304000, "flac", 0, false),
];

export const INITIAL_MIXES: Mix[] = [
  {
    id: "mix-daily",
    kind: "daily",
    title: "Микс дня",
    subtitle: "Частые треки и близкие жанры",
    genre: null,
    coverUrl: makeCoverSvg("#4b2563", "#191026", "#d0bcff", "ДЕНЬ", "circles"),
    accentColor: "#9A6FE8",
    trackIds: [1, 8, 13, 17, 28, 5, 21, 29],
    isFavorite: false,
  },
  {
    id: "mix-weekly",
    kind: "weekly",
    title: "Открытия недели",
    subtitle: "Забытые и ещё не звучавшие треки",
    genre: null,
    coverUrl: makeCoverSvg("#1b4648", "#0c1d20", "#80cbc4", "NEW", "waves"),
    accentColor: "#3D9A91",
    trackIds: [11, 16, 20, 23, 26, 30, 24, 27],
    isFavorite: false,
  },
  {
    id: "mix-genre-rock",
    kind: "genre",
    title: "Микс: Рок",
    subtitle: "Подборка по жанру",
    genre: "Рок",
    coverUrl: makeCoverSvg("#542024", "#1b0d10", "#ef9a9a", "РОК", "grid"),
    accentColor: "#D85C5C",
    trackIds: [1, 2, 3, 4, 5, 6, 12, 13, 15],
    isFavorite: false,
  },
  {
    id: "mix-genre-elec",
    kind: "genre",
    title: "Микс: Электроника",
    subtitle: "Подборка по жанру",
    genre: "Электроника",
    coverUrl: makeCoverSvg("#4a3316", "#1a1309", "#ffcc80", "ЭЛЕК", "vinyl"),
    accentColor: "#D99B26",
    trackIds: [7, 8, 9, 10, 11, 21, 22, 23, 24],
    isFavorite: false,
  },
  {
    id: "mix-genre-jazz",
    kind: "genre",
    title: "Микс: Джаз и Хип-хоп",
    subtitle: "Подборка по жанру",
    genre: "Джаз",
    coverUrl: makeCoverSvg("#1c3454", "#0c1626", "#90caf9", "JAZZ", "circles"),
    accentColor: "#4A8FD6",
    trackIds: [17, 18, 19, 20, 25, 26, 27],
    isFavorite: false,
  },
];

export const INITIAL_PLAYLISTS: Playlist[] = [
  {
    id: "pl-night",
    name: "Ночной код",
    subtitle: "Локальный плейлист",
    coverUrl: makeCoverSvg("#1f2847", "#0d1121", "#9fa8da", "CODE", "waves"),
    accentColor: "#5C6BC0",
    trackIds: [8, 13, 17, 21, 28, 29],
    isFavorite: true,
    createdAt: "2026-11-20T21:00:00.000Z",
  },
  {
    id: "pl-favorites",
    name: "Любимый FLAC",
    subtitle: "Локальный плейлист",
    coverUrl: makeCoverSvg("#462135", "#190c14", "#f48fb1", "FLAC", "vinyl"),
    accentColor: "#C85A82",
    trackIds: [1, 5, 13, 15, 25, 29],
    isFavorite: false,
    createdAt: "2026-11-22T10:00:00.000Z",
  },
];

export const INITIAL_FOLDERS: MediaFolder[] = [
  {
    id: 1,
    path: "C:\\Users\\User\\Music",
    recursive: true,
    trackCount: INITIAL_TRACKS.length,
    lastScanAt: "2026-11-28T16:45:00.000Z",
    status: "idle",
  },
];

export const INITIAL_LYRICS: Record<number, TrackLyrics> = {
  1: {
    trackId: 1,
    isSynced: true,
    source: "lrc",
    lines: [
      { timeMs: 0, text: "Тёплое место, но улицы ждут" },
      { timeMs: 12000, text: "Отпечатков наших ног." },
      { timeMs: 24000, text: "Звёздная пыль — на сапогах." },
      { timeMs: 36000, text: "Мягкое кресло, клетчатый плед," },
      { timeMs: 48000, text: "Не нажатый вовремя курок." },
      { timeMs: 60000, text: "Солнечный день — в ослепительных снах." },
      { timeMs: 74000, text: "Группа крови — на рукаве," },
      { timeMs: 86000, text: "Мой порядковый номер — на рукаве," },
      { timeMs: 98000, text: "Пожелай мне удачи в бою, пожелай мне:" },
      { timeMs: 112000, text: "Не остаться в этой траве," },
      { timeMs: 124000, text: "Не остаться в этой траве." },
      { timeMs: 136000, text: "Пожелай мне удачи, пожелай мне удачи!" },
    ],
  },
  8: {
    trackId: 8,
    isSynced: true,
    source: "lrc",
    lines: [
      { timeMs: 0, text: "I didn't want to be the one to forget" },
      { timeMs: 15000, text: "I thought of everything I'd never regret" },
      { timeMs: 30000, text: "A little time with you is all that I get" },
      { timeMs: 45000, text: "That's all we need because it's all we can take" },
      { timeMs: 62000, text: "One thing I never see the same when you're 'round" },
      { timeMs: 78000, text: "I don't believe in him, his lips on the ground" },
      { timeMs: 95000, text: "And we will never be alone again" },
      { timeMs: 112000, text: "'Cause it doesn't happen every day" },
    ],
  },
};

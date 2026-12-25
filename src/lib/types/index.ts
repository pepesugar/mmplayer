// ---------------------------------------------------------------------------
// Backend IPC contracts (Rust Tauri commands & events)
// ---------------------------------------------------------------------------

export interface Folder {
  id: number;
  path: string;
  recursive: boolean;
  addedAt: string;
  lastScanAt: string | null;
}

export interface ScanResult {
  added: number;
  updated: number;
  unchanged: number;
  missing: number;
  failed: number;
  total: number;
}

export interface ScanProgress {
  folderId: number;
  processed: number;
  total: number;
}

export interface TrackItem {
  id: number;
  path: string;
  title: string;
  artistName: string;
  /** Individual track artists from the track_artists junction (position 0 = primary). */
  artists?: string[];
  /** All artists of the album (union of track_artists across the album's tracks). */
  albumArtists?: string[];
  albumTitle: string;
  /** Album row id in the DB — stable album identity independent of track artists. */
  albumId: number | null;
  /** Album artist name (albums.artist_id); may differ from artistName (feat./compilations). */
  albumArtistName: string | null;
  /** Track genres from the track_genres junction; empty for tracks without genres. */
  genres?: string[];
  format: string;
  sampleRate?: number | null;
  bitDepth?: number | null;
  channels?: number | null;
  durationMs: number;
  fileSize: number;
  trackNumber: number | null;
  /** Номер диска из тега (для многодисковых альбомов); null, если не задан. */
  discNumber: number | null;
  year: number | null;
  available: boolean;
  /** Path to the backend-cached cover (always inside app_data_dir()/covers); null outside Tauri. */
  coverPath: string | null;
}

export type LibraryStats = number;

export type RepeatMode = "off" | "all" | "one";
export type PlaybackState = "playing" | "paused" | "stopped";

export interface PlayerSnapshot {
  state: PlaybackState;
  trackId: number | null;
  positionMs: number;
  durationMs: number;
  volume: number;
  shuffle: boolean;
  repeat: RepeatMode;
  queueLen: number;
  queuePos: number | null;
}

export interface PlaybackProgressPayload {
  trackId: number | null;
  positionMs: number;
  durationMs: number;
}

export interface TrackStartedPayload {
  trackId: number;
  positionMs?: number;
  durationMs?: number;
}

export interface TrackEndedPayload {
  trackId: number;
  playedMs: number;
  completed: boolean;
}

export interface PlayerStatePayload {
  state: PlaybackState;
}

export interface TrackErrorPayload {
  trackId: number;
  message: string;
}

export interface QueueSnapshot {
  trackIds: number[];
  currentIndex: number | null;
  shuffle: boolean;
  repeat: RepeatMode;
  revision: number;
}

export interface PlaylistItem {
  id: number;
  name: string;
  description?: string;
  isFavorites: boolean;
  trackIds: number[];
  /** Пользовательская обложка (путь внутри каталога covers) или null — коллаж из треков. */
  coverPath: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface MixItem {
  id: string;
  kind: MixKind;
  title: string;
  subtitle: string;
  genre: string | null;
  trackIds: number[];
}

/** Результат импорта плейлиста из M3U8 (команда import_playlist). */
export interface ImportPlaylistResult {
  playlist: PlaylistItem;
  /** Сколько путей удалось сопоставить с треками фонотеки. */
  resolved: number;
  /** Сколько путей не найдено в фонотеке (пропущены). */
  skipped: number;
}

// ---------------------------------------------------------------------------
// Frontend UI domain models
// ---------------------------------------------------------------------------

export type AudioFormat = "flac" | "mp3" | "opus" | "ogg";

/** Ссылка на исполнителя: сущность из библиотеки (для клика) + отображаемое имя. */
export interface ArtistRef {
  id: number;
  name: string;
}

export interface Track {
  id: number;
  path?: string;
  title: string;
  artistId: number;
  artistName: string;
  /** Все исполнители трека (junction track_artists, position 0 = основной); null при отсутствии. */
  artists?: ArtistRef[];
  albumId: number;
  albumTitle: string;
  albumCoverUrl: string | null;
  albumAccentColor: string;
  genre: string;
  /** Individual genre tags; used for the Genres section grouping. */
  genres?: string[];
  year: number | null;
  discNumber: number;
  trackNumber: number;
  durationMs: number;
  format: AudioFormat;
  sampleRate?: number | null;
  bitDepth?: number | null;
  channels?: number | null;
  bitrateKbps?: number | null;
  playCount: number;
  isFavorite: boolean;
  addedAt: string;
}

export interface Album {
  id: number;
  /** SQLite albums.id for persistent operations (e.g. favorite_albums); null/undefined in mock mode. */
  dbAlbumId?: number | null;
  title: string;
  artistId: number;
  /** Display name: primary album artist, or all album artists joined for collab albums. */
  artistName: string;
  /** Все исполнители альбома (junction/album_artists); пусто для сольных альбомов без списка. */
  artists?: ArtistRef[];
  year: number | null;
  coverUrl: string | null;
  accentColor: string;
  trackCount: number;
  totalDurationMs: number;
  isFavorite: boolean;
  addedAt: string;
}

export interface Artist {
  id: number;
  name: string;
  avatarUrl: string | null;
  accentColor: string;
  albumCount: number;
  trackCount: number;
  /** Ids of albums the artist participates in (incl. collabs via track_artists). */
  albumIds?: number[];
}

export type ReleaseKind = "album" | "mix" | "playlist" | "genre";
export type MixKind = "daily" | "weekly" | "genre";

export interface Mix {
  id: string;
  kind: MixKind;
  title: string;
  subtitle: string;
  genre: string | null;
  coverUrl: string | null;
  /** Up to 4 unique real track cover URLs for 2×2 collage rendering. */
  coverUrls?: string[];
  accentColor: string;
  trackIds: number[];
  isFavorite: boolean;
}

export interface Playlist {
  id: string;
  /** SQLite playlists.id when backed by Rust DB. */
  dbId?: number;
  name: string;
  description?: string;
  subtitle: string;
  coverUrl: string | null;
  /** Up to 4 unique real track cover URLs for 2×2 collage rendering. */
  coverUrls?: string[];
  /** Пользовательская обложка (asset:// URL из cover_path БД) — перекрывает коллаж. */
  customCoverUrl?: string | null;
  accentColor: string;
  trackIds: number[];
  isFavorite: boolean;
  /** True for the pre-seeded system "Избранное" playlist. */
  isFavorites?: boolean;
  createdAt: string;
}

export interface ReleaseView {
  id: string;
  kind: ReleaseKind;
  title: string;
  subtitle: string;
  artistId: number | null;
  /** Все исполнители альбома (для раздельных ссылок в шапке релиза). */
  artists?: ArtistRef[];
  year: number | null;
  coverUrl: string | null;
  /** Up to 4 unique real track cover URLs for collage covers (mixes & playlists). */
  coverUrls?: string[];
  accentColor: string;
  isFavorite: boolean;
  isFavorites?: boolean;
  tracks: Track[];
}

export interface LyricLine {
  timeMs: number | null;
  text: string;
}

export interface TrackLyrics {
  trackId: number;
  isSynced: boolean;
  source: "lrc" | "sylt" | "uslt" | "plain";
  lines: LyricLine[];
  /**
   * Informational only: the LRC offset is already normalized by the backend
   * into line.timeMs; the UI always uses timeMs without any shifting.
   */
  offsetMs?: number;
}

export type ThemeMode = "system" | "light" | "dark" | "oled";
export type ResolvedTheme = "light" | "dark" | "oled";
export type DynamicColorScope = "accent" | "full";
/** Три гармонизированных цвета обложки для живого фона полноэкранного плеера. */
export type AmbientPalette = [string, string, string];
export type LibraryViewMode = "grid" | "list";
export type LibrarySection =
  | "home"
  | "tracks"
  | "albums"
  | "artists"
  | "genres"
  | "playlists";

export interface TrackAudioInfo {
  trackId: number;
  codec: string;
  bitrateKbps: number | null;
  sampleRate: number | null;
  bitDepth: number | null;
  channels: number | null;
}

/** Технические параметры файла с диска (для экрана свойств трека). */
export interface TrackFileAudio {
  fileType: string;
  durationMs: number;
  overallBitrateKbps: number | null;
  audioBitrateKbps: number | null;
  sampleRate: number | null;
  bitDepth: number | null;
  channels: number | null;
}

/** Запись тега: ключ, нативный ключ формата и все значения. */
export interface TrackTagEntry {
  key: string;
  nativeKey: string | null;
  description: string;
  values: string[];
}

/** Теговый блок файла (ID3v2, Vorbis Comments, APE…), в том числе пустой. */
export interface TrackTagGroup {
  tagType: string;
  entries: TrackTagEntry[];
  pictureCount: number;
}

export interface TrackPictureInfo {
  tagType: string;
  pictureType: string;
  mimeType: string | null;
  sizeBytes: number;
}

export interface TrackFileProperties {
  audio: TrackFileAudio;
  tagGroups: TrackTagGroup[];
  pictures: TrackPictureInfo[];
}

/** Сведения о треке из библиотеки (БД). */
export interface TrackLibraryInfo {
  path: string;
  title: string;
  artistName: string;
  artists: string[];
  albumTitle: string;
  albumArtistName: string;
  year: number | null;
  discNumber: number | null;
  trackNumber: number | null;
  format: string;
  sampleRate: number | null;
  bitDepth: number | null;
  channels: number | null;
  durationMs: number;
  fileSize: number | null;
  mtimeMs: number | null;
  addedAt: string;
  playCount: number;
  totalPlayedMs: number;
  lastPlayedAt: string | null;
  rating: number;
  available: boolean;
  genres: string[];
  lyricsSource: string | null;
  lyricsSynced: boolean;
  lyricsOffsetMs: number;
}

/** Полный ответ команды get_track_properties. */
export interface TrackProperties {
  trackId: number;
  library: TrackLibraryInfo;
  file: TrackFileProperties | null;
  fileError: string | null;
}

export type AlbumSortField = "title" | "artist" | "year";

export type GenreSortField = "name" | "count";

export type TrackSortField =
  | "default"
  | "title"
  | "artistName"
  | "albumTitle"
  | "genre"
  | "year"
  | "durationMs";

export type SortDirection = "asc" | "desc";

export interface MediaFolder {
  id: number;
  path: string;
  recursive: boolean;
  trackCount: number;
  lastScanAt: string | null;
  status: "idle" | "scanning" | "reindexing";
  scanProgress?: { processed: number; total: number } | null;
  lastScanSummary?: string | null;
}

export const EQ_FREQUENCIES = [
  "32",
  "64",
  "125",
  "250",
  "500",
  "1k",
  "2k",
  "4k",
  "8k",
  "16k",
] as const;

/** Режим эквалайзера (serde-контракт нижним регистром). */
export type EqMode = "graphic" | "parametric";

export type ParamBandType =
  | "peaking"
  | "lowShelf"
  | "highShelf"
  | "lowCut"
  | "highCut";

export interface ParamBand {
  bandType: ParamBandType;
  freqHz: number;
  gainDb: number;
  q: number;
}

export type ReplayGainMode = "off" | "track" | "album" | "manual";

export interface DspState {
  bypass: boolean;
  crossfadeSec: number;
  preampDb: number;
  bands: number[];
  eqMode?: EqMode;
  parametricBands?: ParamBand[];
  replayGainMode?: ReplayGainMode;
}

/** Плагин VST-цепочки (serde-контракт VstPluginSpec, camelCase). */
export interface VstPluginInfo {
  id: number;
  path: string;
  name: string;
  enabled: boolean;
  params: number[];
}

export type SettingsTab = "themes" | "storage" | "sound";
export type ArtistTab = "tracks" | "albums";
export type FavoritesTab = "tracks" | "albums";

export type ModalEntry =
  | { type: "release"; releaseId: string; kind: ReleaseKind; tab?: FavoritesTab }
  | { type: "artist"; artistId: number; tab: ArtistTab }
  | { type: "trackInfo"; trackId: number }
  | { type: "settings"; tab: SettingsTab };

export interface HomeOverview {
  mixes: Mix[];
  playlists: Playlist[];
  recentAlbums: Album[];
}

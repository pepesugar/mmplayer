export type AudioFormat = "flac" | "mp3" | "opus" | "ogg";

export interface Track {
  id: number;
  title: string;
  artistId: number;
  artistName: string;
  albumId: number;
  albumTitle: string;
  albumCoverUrl: string | null;
  albumAccentColor: string;
  genre: string;
  year: number | null;
  discNumber: number;
  trackNumber: number;
  durationMs: number;
  format: AudioFormat;
  playCount: number;
  isFavorite: boolean;
  addedAt: string;
}

export interface Album {
  id: number;
  title: string;
  artistId: number;
  artistName: string;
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
}

export type ReleaseKind = "album" | "mix" | "playlist";

export type MixKind = "daily" | "weekly" | "genre";

export interface Mix {
  id: string;
  kind: MixKind;
  title: string;
  subtitle: string;
  genre: string | null;
  coverUrl: string | null;
  accentColor: string;
  trackIds: number[];
  isFavorite: boolean;
}

export interface Playlist {
  id: string;
  name: string;
  subtitle: string;
  coverUrl: string | null;
  accentColor: string;
  trackIds: number[];
  isFavorite: boolean;
  createdAt: string;
}

export interface ReleaseView {
  id: string;
  kind: ReleaseKind;
  title: string;
  subtitle: string;
  artistId: number | null;
  year: number | null;
  coverUrl: string | null;
  accentColor: string;
  isFavorite: boolean;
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
}

export type RepeatMode = "off" | "all" | "one";
export type ThemeMode = "system" | "light" | "dark";
export type LibraryViewMode = "grid" | "list";
export type LibrarySection = "home" | "tracks" | "albums" | "artists";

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

export interface DspState {
  bypass: boolean;
  crossfadeSec: number;
  preampDb: number;
  bands: number[];
}

export type SettingsTab = "themes" | "storage";
export type ArtistTab = "tracks" | "albums";

export type ModalEntry =
  | { type: "release"; releaseId: string; kind: ReleaseKind }
  | { type: "artist"; artistId: number; tab: ArtistTab }
  | { type: "settings"; tab: SettingsTab };

export interface HomeOverview {
  mixes: Mix[];
  playlists: Playlist[];
  recentAlbums: Album[];
}

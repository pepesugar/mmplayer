import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ExportSettingsResult,
  Folder,
  ImportSettingsResult,
  LibraryStats,
  MixItem,
  PlaybackProgressPayload,
  PlayerSnapshot,
  PlayerStatePayload,
  PlaylistItem,
  QueueSnapshot,
  RepeatMode,
  ScanProgress,
  ScanResult,
  TrackEndedPayload,
  TrackErrorPayload,
  TrackItem,
  TrackStartedPayload,
} from "./types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// ---------------------------------------------------------------------------
// Библиотека и индексирование (фаза 2)
// ---------------------------------------------------------------------------

export async function listFolders(): Promise<Folder[]> {
  return invoke<Folder[]>("list_folders");
}

export async function addFolder(path: string): Promise<Folder> {
  return invoke<Folder>("add_folder", { path });
}

export async function removeFolder(folderId: number): Promise<void> {
  return invoke<void>("remove_folder", { folderId });
}

export async function scanFolder(folderId: number): Promise<ScanResult> {
  return invoke<ScanResult>("scan_folder", { folderId });
}

export async function listTracks(): Promise<TrackItem[]> {
  return invoke<TrackItem[]>("list_tracks");
}

export async function searchTracks(query: string): Promise<TrackItem[]> {
  return invoke<TrackItem[]>("search_tracks", { query });
}

export async function libraryStats(): Promise<LibraryStats> {
  return invoke<LibraryStats>("library_stats");
}

// ---------------------------------------------------------------------------
// Плейлисты и «Избранное» (треки + альбомы)
// ---------------------------------------------------------------------------

export async function listPlaylists(): Promise<PlaylistItem[]> {
  return invoke<PlaylistItem[]>("list_playlists");
}

export async function getMixes(): Promise<MixItem[]> {
  return invoke<MixItem[]>("get_mixes");
}

export async function toggleFavoriteTrack(trackId: number): Promise<boolean> {
  return invoke<boolean>("toggle_favorite_track", { trackId });
}

export async function listFavoriteAlbums(): Promise<number[]> {
  return invoke<number[]>("list_favorite_albums");
}

export async function toggleFavoriteAlbum(albumId: number): Promise<boolean> {
  return invoke<boolean>("toggle_favorite_album", { albumId });
}

export async function createPlaylist(
  name: string,
  initialTrackId?: number
): Promise<PlaylistItem> {
  return invoke<PlaylistItem>("create_playlist", {
    name,
    initialTrackId: initialTrackId ?? null,
  });
}

export async function addTrackToPlaylist(
  playlistId: number,
  trackId: number
): Promise<boolean> {
  return invoke<boolean>("add_track_to_playlist", { playlistId, trackId });
}

export async function removeTrackFromPlaylist(
  playlistId: number,
  trackId: number
): Promise<boolean> {
  return invoke<boolean>("remove_track_from_playlist", { playlistId, trackId });
}

export async function onScanProgress(
  handler: (p: ScanProgress) => void
): Promise<() => void> {
  return listen<ScanProgress>("scan-progress", (event) => {
    handler(event.payload);
  });
}

// ---------------------------------------------------------------------------
// Плеер (фаза 3): invoke-обёртки команд (имена snake_case, ключи camelCase)
// ---------------------------------------------------------------------------

export async function playTracks(
  trackIds: number[],
  startIndex: number
): Promise<void> {
  return invoke<void>("play_tracks", { trackIds, startIndex });
}

export async function playTracksShuffled(trackIds: number[]): Promise<void> {
  return invoke<void>("play_tracks_shuffled", { trackIds });
}

export async function playLibraryShuffled(): Promise<void> {
  return invoke<void>("play_library_shuffled");
}

export async function playTrack(trackId: number): Promise<void> {
  return invoke<void>("play_track", { trackId });
}

export async function enqueue(trackIds: number[]): Promise<void> {
  return invoke<void>("enqueue", { trackIds });
}

export async function pause(): Promise<void> {
  return invoke<void>("pause");
}

export async function resume(): Promise<void> {
  return invoke<void>("resume");
}

export async function stop(): Promise<void> {
  return invoke<void>("stop");
}

export async function nextTrack(): Promise<void> {
  return invoke<void>("next_track");
}

export async function previousTrack(): Promise<void> {
  return invoke<void>("previous_track");
}

export async function seek(positionMs: number): Promise<void> {
  return invoke<void>("seek", { positionMs: Math.round(positionMs) });
}

export async function setVolume(volume: number): Promise<void> {
  return invoke<void>("set_volume", { volume });
}

export async function setShuffle(shuffle: boolean): Promise<void> {
  return invoke<void>("set_shuffle", { shuffle });
}

export async function setRepeat(mode: RepeatMode): Promise<void> {
  return invoke<void>("set_repeat", { mode });
}

export async function playerState(): Promise<PlayerSnapshot> {
  return invoke<PlayerSnapshot>("player_state");
}

export async function getQueue(): Promise<QueueSnapshot> {
  return invoke<QueueSnapshot>("get_queue");
}

export async function enqueueNext(trackIds: number[]): Promise<void> {
  return invoke<void>("enqueue_next", { trackIds });
}

export async function playQueueIndex(index: number): Promise<void> {
  return invoke<void>("play_queue_index", { index });
}

export async function removeFromQueue(index: number): Promise<void> {
  return invoke<void>("remove_from_queue", { index });
}

export async function moveQueueItem(
  fromIndex: number,
  toIndex: number
): Promise<void> {
  return invoke<void>("move_queue_item", { fromIndex, toIndex });
}

export async function clearQueue(): Promise<void> {
  return invoke<void>("clear_queue");
}

// ---------------------------------------------------------------------------
// Плеер (фаза 3): подписки на события
// ---------------------------------------------------------------------------

export async function onQueueChanged(
  handler: (q: QueueSnapshot) => void
): Promise<() => void> {
  return listen<QueueSnapshot>("queue-changed", (event) => {
    handler(event.payload);
  });
}

export async function onPlaybackProgress(
  handler: (p: PlaybackProgressPayload) => void
): Promise<() => void> {
  return listen<PlaybackProgressPayload>("playback-progress", (event) => {
    handler(event.payload);
  });
}

export async function onTrackStarted(
  handler: (p: TrackStartedPayload) => void
): Promise<() => void> {
  return listen<TrackStartedPayload>("track-started", (event) => {
    handler(event.payload);
  });
}

export async function onTrackEnded(
  handler: (p: TrackEndedPayload) => void
): Promise<() => void> {
  return listen<TrackEndedPayload>("track-ended", (event) => {
    handler(event.payload);
  });
}

export async function onPlayerState(
  handler: (p: PlayerStatePayload) => void
): Promise<() => void> {
  return listen<PlayerStatePayload>("player-state", (event) => {
    handler(event.payload);
  });
}

export async function onTrackError(
  handler: (p: TrackErrorPayload) => void
): Promise<() => void> {
  return listen<TrackErrorPayload>("track-error", (event) => {
    handler(event.payload);
  });
}

// ---------------------------------------------------------------------------
// Настройки, экспорт и импорт конфигурации
// ---------------------------------------------------------------------------

export async function getSettings(): Promise<Record<string, string>> {
  return invoke<Record<string, string>>("get_settings");
}

export async function updateSetting(key: string, value: string): Promise<void> {
  return invoke<void>("update_setting", { key, value });
}

export async function updateSettingsBatch(
  settings: Record<string, string>
): Promise<number> {
  return invoke<number>("update_settings_batch", { settings });
}

export async function exportSettingsToFile(
  path: string,
  extraSettings?: Record<string, string>
): Promise<ExportSettingsResult> {
  return invoke<ExportSettingsResult>("export_settings_to_file", {
    path,
    extraSettings: extraSettings ?? null,
  });
}

export async function importSettingsFromFile(
  path: string
): Promise<ImportSettingsResult> {
  return invoke<ImportSettingsResult>("import_settings_from_file", { path });
}

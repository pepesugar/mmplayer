import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
	Folder,
	LibraryStats,
	PlaybackProgressPayload,
	PlayerSnapshot,
	PlayerStatePayload,
	RepeatMode,
	ScanProgress,
	ScanResult,
	TrackEndedPayload,
	TrackErrorPayload,
	TrackItem,
	TrackStartedPayload,
} from './types.js';

export async function listFolders(): Promise<Folder[]> {
	return invoke<Folder[]>('list_folders');
}

export async function addFolder(path: string): Promise<Folder> {
	return invoke<Folder>('add_folder', { path });
}

export async function removeFolder(folderId: number): Promise<void> {
	return invoke<void>('remove_folder', { folderId });
}

export async function scanFolder(folderId: number): Promise<ScanResult> {
	return invoke<ScanResult>('scan_folder', { folderId });
}

export async function listTracks(): Promise<TrackItem[]> {
	const tracks = await invoke<TrackItem[]>('list_tracks');
	return tracks.slice(0, 200);
}

export async function searchTracks(query: string): Promise<TrackItem[]> {
	const tracks = await invoke<TrackItem[]>('search_tracks', { query });
	return tracks.slice(0, 200);
}

export async function libraryStats(): Promise<LibraryStats> {
	return invoke<LibraryStats>('library_stats');
}

export async function onScanProgress(
	handler: (p: ScanProgress) => void
): Promise<() => void> {
	return listen<ScanProgress>('scan-progress', (event) => {
		handler(event.payload);
	});
}

// ---------------------------------------------------------------------------
// Плеер (фаза 3): invoke-обёртки команд (имена snake_case, ключи camelCase)
// ---------------------------------------------------------------------------

/** Заменить очередь и начать воспроизведение с `startIndex`. */
export async function playTracks(trackIds: number[], startIndex: number): Promise<void> {
	return invoke<void>('play_tracks', { trackIds, startIndex });
}

/** Играть один трек (очередь из одного элемента). */
export async function playTrack(trackId: number): Promise<void> {
	return invoke<void>('play_track', { trackId });
}

/** Добавить треки в конец текущей очереди без прерывания воспроизведения. */
export async function enqueue(trackIds: number[]): Promise<void> {
	return invoke<void>('enqueue', { trackIds });
}

/** Пауза. */
export async function pause(): Promise<void> {
	return invoke<void>('pause');
}

/** Продолжить воспроизведение. */
export async function resume(): Promise<void> {
	return invoke<void>('resume');
}

/** Остановить (очередь сохраняется). */
export async function stop(): Promise<void> {
	return invoke<void>('stop');
}

/** Ручной переход к следующему треку. */
export async function nextTrack(): Promise<void> {
	return invoke<void>('next_track');
}

/** Ручной переход к предыдущему треку (позиция > 3000 мс — рестарт текущего). */
export async function previousTrack(): Promise<void> {
	return invoke<void>('previous_track');
}

/** Перемотка активного трека, мс (клампится к [0, duration] в плеере). */
export async function seek(positionMs: number): Promise<void> {
	return invoke<void>('seek', { positionMs });
}

/** Громкость 0.0..=1.0 (валидацию диапазона выполняет бэкенд). */
export async function setVolume(volume: number): Promise<void> {
	return invoke<void>('set_volume', { volume });
}

/** Случайный порядок вкл/выкл. */
export async function setShuffle(shuffle: boolean): Promise<void> {
	return invoke<void>('set_shuffle', { shuffle });
}

/** Режим повтора: 'off' | 'all' | 'one'. */
export async function setRepeat(mode: RepeatMode): Promise<void> {
	return invoke<void>('set_repeat', { mode });
}

/** Снимок состояния плеера. */
export async function playerState(): Promise<PlayerSnapshot> {
	return invoke<PlayerSnapshot>('player_state');
}

// ---------------------------------------------------------------------------
// Плеер (фаза 3): подписки на события (unlisten-паттерн onScanProgress)
// ---------------------------------------------------------------------------

/** Прогресс воспроизведения (~10 Гц, только в playing). */
export async function onPlaybackProgress(
	handler: (p: PlaybackProgressPayload) => void
): Promise<() => void> {
	return listen<PlaybackProgressPayload>('playback-progress', (event) => {
		handler(event.payload);
	});
}

/** Начало воспроизведения нового трека. */
export async function onTrackStarted(
	handler: (p: TrackStartedPayload) => void
): Promise<() => void> {
	return listen<TrackStartedPayload>('track-started', (event) => {
		handler(event.payload);
	});
}

/** Завершение трека (естественное или ручное переключение). */
export async function onTrackEnded(
	handler: (p: TrackEndedPayload) => void
): Promise<() => void> {
	return listen<TrackEndedPayload>('track-ended', (event) => {
		handler(event.payload);
	});
}

/** Смена состояния воспроизведения (playing/paused/stopped). */
export async function onPlayerState(
	handler: (p: PlayerStatePayload) => void
): Promise<() => void> {
	return listen<PlayerStatePayload>('player-state', (event) => {
		handler(event.payload);
	});
}

/** Ошибка декодирования/открытия трека (бэкенд авто-skip'ает к следующему). */
export async function onTrackError(
	handler: (p: TrackErrorPayload) => void
): Promise<() => void> {
	return listen<TrackErrorPayload>('track-error', (event) => {
		handler(event.payload);
	});
}

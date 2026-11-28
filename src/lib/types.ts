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
	albumTitle: string;
	format: string;
	durationMs: number;
	fileSize: number;
	trackNumber: number | null;
	year: number | null;
	available: boolean;
}

export type LibraryStats = number;

// ---------------------------------------------------------------------------
// Плеер (фаза 3): типы контракта Tauri-команд и событий
// ---------------------------------------------------------------------------

/** Режим повтора (serde-контракт бэкенда: `lowercase`). */
export type RepeatMode = 'off' | 'all' | 'one';

/** Состояние воспроизведения (serde-контракт бэкенда: `lowercase`). */
export type PlaybackState = 'playing' | 'paused' | 'stopped';

/**
 * Снимок состояния плеера — ответ команды `player_state`
 * (serde `rename_all = "camelCase"` на бэкенде; `trackId`/`queuePos` —
 * `Option` на бэкенде, поэтому `null` допустим).
 */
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

/** Payload события `playback-progress` (~10 Гц, только в playing). */
export interface PlaybackProgressPayload {
	/** Snapshot `track_id` — `Option<i64>` на бэкенде. */
	trackId: number | null;
	positionMs: number;
	durationMs: number;
}

/** Payload события `track-started`. */
export interface TrackStartedPayload {
	trackId: number;
}

/** Payload события `track-ended`. */
export interface TrackEndedPayload {
	trackId: number;
	playedMs: number;
	completed: boolean;
}

/** Payload события `player-state`. */
export interface PlayerStatePayload {
	state: PlaybackState;
}

/** Payload события `track-error`. */
export interface TrackErrorPayload {
	trackId: number;
	message: string;
}

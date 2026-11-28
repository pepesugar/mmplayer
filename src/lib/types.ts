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

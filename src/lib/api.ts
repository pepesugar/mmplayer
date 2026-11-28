import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Folder, LibraryStats, ScanProgress, ScanResult, TrackItem } from './types.js';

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

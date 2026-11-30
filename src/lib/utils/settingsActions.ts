import {
  exportSettingsToFile,
  getSettings,
  importSettingsFromFile,
  isTauriRuntime,
} from "$lib/api";
import { api } from "$lib/api/client";
import { dspStore } from "$lib/stores/dsp.svelte";
import { libraryStore } from "$lib/stores/library.svelte";
import { playerStore } from "$lib/stores/player.svelte";
import { themeStore } from "$lib/stores/theme.svelte";
import type { ExportSettingsResult, ImportSettingsResult } from "$lib/types";
import {
  SETTINGS_BACKUP_FORMAT_VERSION,
  collectAppSettingsSnapshot,
  formatExportSummary,
  formatImportSummary,
  parseAppSettings,
  parseBrowserSettingsBackupJson,
  type BrowserSettingsBackup,
} from "$lib/utils/settingsSync";

export type ExportActionOutcome =
  | { cancelled: true }
  | { cancelled: false; result: ExportSettingsResult; message: string };

export type ImportActionOutcome =
  | { cancelled: true }
  | { cancelled: false; result: ImportSettingsResult; message: string };

export function collectCurrentSettings(): Record<string, string> {
  return collectAppSettingsSnapshot({
    themeMode: themeStore.mode,
    dynamicColorScope: themeStore.dynamicScope,
    dsp: dspStore.snapshot,
    playerVolume: playerStore.volume,
    playerShuffle: playerStore.shuffle,
    playerRepeat: playerStore.repeatMode,
    playerLyricsVisible: playerStore.lyricsVisible,
    sidebarExpanded: libraryStore.sidebarExpanded,
    tracksViewMode: libraryStore.tracksViewMode,
    albumsViewMode: libraryStore.albumsViewMode,
    artistsViewMode: libraryStore.artistsViewMode,
    trackSortField: libraryStore.trackSortField,
    trackSortDir: libraryStore.trackSortDir,
    albumSortField: libraryStore.albumSortField,
    albumSortDir: libraryStore.albumSortDir,
  });
}

export function applySettingsRecord(raw: Record<string, string>): void {
  const parsed = parseAppSettings(raw);

  if (parsed.themeMode) {
    themeStore.setMode(parsed.themeMode);
  }
  if (parsed.dynamicColorScope) {
    themeStore.setDynamicScope(parsed.dynamicColorScope);
  }
  if (parsed.dsp) {
    dspStore.applyState(parsed.dsp);
  }
  if (parsed.playerVolume !== undefined) {
    playerStore.setVolume(parsed.playerVolume);
  }
  if (parsed.playerShuffle !== undefined && playerStore.shuffle !== parsed.playerShuffle) {
    playerStore.toggleShuffle();
  }
  if (parsed.playerRepeat !== undefined) {
    playerStore.setRepeatMode(parsed.playerRepeat);
  }
  if (parsed.playerLyricsVisible !== undefined) {
    playerStore.lyricsVisible = parsed.playerLyricsVisible;
  }
  if (parsed.sidebarExpanded !== undefined) {
    libraryStore.sidebarExpanded = parsed.sidebarExpanded;
  }
  if (parsed.tracksViewMode !== undefined) {
    libraryStore.tracksViewMode = parsed.tracksViewMode;
  }
  if (parsed.albumsViewMode !== undefined) {
    libraryStore.albumsViewMode = parsed.albumsViewMode;
  }
  if (parsed.artistsViewMode !== undefined) {
    libraryStore.artistsViewMode = parsed.artistsViewMode;
  }
  if (parsed.trackSortField !== undefined) {
    libraryStore.trackSortField = parsed.trackSortField;
  }
  if (parsed.trackSortDir !== undefined) {
    libraryStore.trackSortDir = parsed.trackSortDir;
  }
  if (parsed.albumSortField !== undefined) {
    libraryStore.albumSortField = parsed.albumSortField;
  }
  if (parsed.albumSortDir !== undefined) {
    libraryStore.albumSortDir = parsed.albumSortDir;
  }
}

export async function hydrateSettingsFromBackend(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const raw = await getSettings();
    if (Object.keys(raw).length > 0) {
      applySettingsRecord(raw);
    }
  } catch {
    // Non-fatal: keep local/default store values when backend settings are unavailable.
  }
}

function downloadJsonInBrowser(filename: string, json: string): void {
  const blob = new Blob([json], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

function pickJsonFileInBrowser(): Promise<string | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".json,application/json";
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) {
        resolve(null);
        return;
      }
      try {
        resolve(await file.text());
      } catch {
        resolve(null);
      }
    };
    input.oncancel = () => resolve(null);
    input.click();
  });
}

export async function exportSettingsAction(): Promise<ExportActionOutcome> {
  const snapshot = collectCurrentSettings();

  if (isTauriRuntime()) {
    const path = await api.pickExportSettingsPath();
    if (!path) return { cancelled: true };
    const result = await exportSettingsToFile(path, snapshot);
    return {
      cancelled: false,
      result,
      message: formatExportSummary(result),
    };
  }

  const backup: BrowserSettingsBackup = {
    formatVersion: SETTINGS_BACKUP_FORMAT_VERSION,
    appVersion: "4.2.0",
    exportedAt: new Date().toISOString(),
    settings: snapshot,
    folders: libraryStore.folders.map((f) => ({
      path: f.path,
      recursive: f.recursive,
    })),
    eqPresets: [
      {
        name: "Плоский",
        preampDb: 0,
        bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        isDefault: true,
      },
    ],
  };

  downloadJsonInBrowser(
    "mmplayer-settings.json",
    JSON.stringify(backup, null, 2)
  );
  const result: ExportSettingsResult = {
    path: "mmplayer-settings.json",
    settingsCount: Object.keys(snapshot).length,
    foldersCount: backup.folders.length,
    presetsCount: backup.eqPresets.length,
  };
  return {
    cancelled: false,
    result,
    message: formatExportSummary(result),
  };
}

export async function importSettingsAction(): Promise<ImportActionOutcome> {
  if (isTauriRuntime()) {
    const path = await api.pickImportSettingsPath();
    if (!path) return { cancelled: true };
    const result = await importSettingsFromFile(path);
    applySettingsRecord(result.settings);
    if (result.addedFolders > 0) {
      await libraryStore.refreshFromBackend();
    }
    return {
      cancelled: false,
      result,
      message: formatImportSummary(result),
    };
  }

  const rawText = await pickJsonFileInBrowser();
  if (rawText === null) return { cancelled: true };
  const backup = parseBrowserSettingsBackupJson(rawText);
  applySettingsRecord(backup.settings);
  const result: ImportSettingsResult = {
    settingsCount: Object.keys(backup.settings).length,
    addedFolders: 0,
    existingFolders: backup.folders.length,
    skippedFolders: [],
    importedPresets: backup.eqPresets.length,
    settings: backup.settings,
  };
  return {
    cancelled: false,
    result,
    message: formatImportSummary(result),
  };
}

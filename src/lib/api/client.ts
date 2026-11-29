import { invoke } from "@tauri-apps/api/core";
import type { DspState, ThemeMode, TrackLyrics } from "$lib/types";
import { INITIAL_LYRICS } from "./mockData";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/**
 * Calls a Tauri IPC command when running inside Tauri and falls back cleanly
 * when the backend command is not yet registered.
 */
async function safeInvoke<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  fallback: () => T | Promise<T>
): Promise<T> {
  if (!isTauriRuntime()) {
    return fallback();
  }
  try {
    return await invoke<T>(command, args);
  } catch {
    return fallback();
  }
}

export const api = {
  async pickFolderPath(): Promise<string | null> {
    if (isTauriRuntime()) {
      try {
        const { open } = await import("@tauri-apps/plugin-dialog");
        const selected = await open({
          directory: true,
          multiple: false,
          title: "Выберите папку с музыкой",
        });
        if (typeof selected === "string") return selected;
        return null;
      } catch {
        // Fallback when dialog plugin is not yet initialized in Rust
      }
    }
    const stamp = Math.floor(Math.random() * 90 + 10);
    return `D:\\Music\\Collection_${stamp}`;
  },

  async saveThemeMode(mode: ThemeMode): Promise<void> {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("mmplayer.themeMode", mode);
    }
    await safeInvoke("update_setting", { key: "theme_mode", value: mode }, () => undefined);
  },

  loadThemeMode(): ThemeMode {
    if (typeof localStorage !== "undefined") {
      const saved = localStorage.getItem("mmplayer.themeMode");
      if (saved === "system" || saved === "light" || saved === "dark") {
        return saved;
      }
    }
    return "dark";
  },

  async getTrackLyrics(trackId: number): Promise<TrackLyrics | null> {
    return safeInvoke<TrackLyrics | null>(
      "get_track_lyrics",
      { trackId },
      () => INITIAL_LYRICS[trackId] ?? null
    );
  },

  async syncDspState(state: DspState): Promise<void> {
    await safeInvoke("set_dsp_state", { state }, () => undefined);
  },

  async scanFolder(folderId: number): Promise<void> {
    await safeInvoke("scan_folder", { folderId }, () => undefined);
  },

  async reindexFolder(folderId: number): Promise<void> {
    await safeInvoke("reindex_folder", { folderId }, () => undefined);
  },

  async removeFolder(folderId: number): Promise<void> {
    await safeInvoke("remove_folder", { folderId }, () => undefined);
  },
};

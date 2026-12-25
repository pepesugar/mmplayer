import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime, onSpectrum as onSpectrumEvent } from "$lib/api";
import type {
  DynamicColorScope,
  DspState,
  ThemeMode,
  TrackAudioInfo,
  TrackLyrics,
  TrackProperties,
  VstPluginInfo,
} from "$lib/types";
import { INITIAL_LYRICS } from "./mockData";

/**
 * Calls an optional/future Tauri IPC command and falls back cleanly
 * when not yet implemented on the Rust side.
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
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({
        directory: true,
        multiple: false,
        title: "Выберите папку с музыкой",
      });
      if (typeof selected === "string") return selected;
      return null;
    }
    const stamp = Math.floor(Math.random() * 90 + 10);
    return `D:\\Music\\Collection_${stamp}`;
  },

  /** Выбрать изображение обложки плейлиста (jpg/png/webp). */
  async pickCoverImage(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      title: "Выберите изображение обложки",
      filters: [
        { name: "Изображения", extensions: ["jpg", "jpeg", "png", "webp"] },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },

  /** Прочитать локальный файл обложки как data-URL для предпросмотра в окне редактора. */
  async readCoverImagePreview(imagePath: string): Promise<string | null> {
    if (!isTauriRuntime()) return imagePath;
    try {
      return await invoke<string>("read_cover_image_preview", { imagePath });
    } catch {
      return null;
    }
  },

  /** Сохранить плейлист в файл M3U8 (возвращает выбранный путь или null). */
  async pickM3uSavePath(playlistName: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const selected = await save({
      title: "Экспортировать плейлист",
      defaultPath: `${playlistName}.m3u8`,
      filters: [{ name: "Плейлист M3U8", extensions: ["m3u8", "m3u"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  /** Выбрать файл M3U8 для импорта (возвращает путь или null). */
  async pickM3uOpenPath(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      title: "Импортировать плейлист",
      filters: [{ name: "Плейлист M3U8", extensions: ["m3u8", "m3u"] }],
    });
    return typeof selected === "string" ? selected : null;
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
      if (
        saved === "system" ||
        saved === "light" ||
        saved === "dark" ||
        saved === "oled"
      ) {
        return saved;
      }
    }
    return "dark";
  },

  async saveDynamicColorScope(scope: DynamicColorScope): Promise<void> {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("mmplayer.dynamicColorScope", scope);
    }
    await safeInvoke(
      "update_setting",
      { key: "dynamic_color_scope", value: scope },
      () => undefined
    );
  },

  loadDynamicColorScope(): DynamicColorScope {
    if (typeof localStorage !== "undefined") {
      const saved = localStorage.getItem("mmplayer.dynamicColorScope");
      if (saved === "accent" || saved === "full") {
        return saved;
      }
    }
    return "accent";
  },

  async saveAmbientBackground(enabled: boolean): Promise<void> {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem("mmplayer.ambientBackground", enabled ? "1" : "0");
    }
    await safeInvoke(
      "update_setting",
      { key: "ambient_background", value: enabled ? "true" : "false" },
      () => undefined
    );
  },

  loadAmbientBackground(): boolean {
    if (typeof localStorage !== "undefined") {
      const saved = localStorage.getItem("mmplayer.ambientBackground");
      if (saved === "0" || saved === "false") {
        return false;
      }
    }
    return true;
  },

  /** Переключить настоящий безрамочный полноэкранный режим окна ОС (скрывает шапку Windows и панель задач). */
  async setWindowFullscreen(enabled: boolean): Promise<boolean> {
    if (isTauriRuntime()) {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const win = getCurrentWindow();
        await win.setFullscreen(enabled);
        return await win.isFullscreen();
      } catch {
        return enabled;
      }
    }
    if (typeof document !== "undefined") {
      try {
        if (
          enabled &&
          !document.fullscreenElement &&
          typeof document.documentElement.requestFullscreen === "function"
        ) {
          await document.documentElement.requestFullscreen();
        } else if (
          !enabled &&
          document.fullscreenElement &&
          typeof document.exitFullscreen === "function"
        ) {
          await document.exitFullscreen();
        }
      } catch {
        // Ignore browser fullscreen gesture errors in non-Tauri dev previews.
      }
    }
    return enabled;
  },

  async getTrackLyrics(trackId: number): Promise<TrackLyrics | null> {
    return safeInvoke<TrackLyrics | null>(
      "get_track_lyrics",
      { trackId },
      () => (isTauriRuntime() ? null : (INITIAL_LYRICS[trackId] ?? null))
    );
  },

  async getTrackAudioInfo(trackId: number): Promise<TrackAudioInfo | null> {
    return safeInvoke<TrackAudioInfo | null>(
      "get_track_audio_info",
      { trackId },
      () => null
    );
  },

  async getTrackProperties(trackId: number): Promise<TrackProperties | null> {
    return safeInvoke<TrackProperties | null>(
      "get_track_properties",
      { trackId },
      () => null
    );
  },

  async loadDspState(): Promise<DspState | null> {
    return safeInvoke<DspState | null>("get_dsp_state", undefined, () => {
      if (typeof localStorage === "undefined") return null;
      const raw = localStorage.getItem("mmplayer.dspState");
      if (!raw) return null;
      try {
        return JSON.parse(raw) as DspState;
      } catch {
        return null;
      }
    });
  },

  async syncDspState(state: DspState): Promise<void> {
    if (typeof localStorage !== "undefined") {
      try {
        localStorage.setItem("mmplayer.dspState", JSON.stringify(state));
      } catch {
        // Ignore storage quota errors in non-Tauri environments.
      }
    }
    await safeInvoke("set_dsp_state", { state }, () => undefined);
  },

  /** Выбрать DLL-файл VST-плагина (возвращает путь или null). */
  async pickVstDll(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      title: "Добавить VST-плагин",
      filters: [{ name: "VST-плагин", extensions: ["dll"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  async getVstPlugins(): Promise<VstPluginInfo[]> {
    return safeInvoke<VstPluginInfo[]>("list_vst_plugins", undefined, () => []);
  },

  /** Добавить плагин по пути; возвращает созданный spec или null при ошибке. */
  async addVstPlugin(path: string): Promise<VstPluginInfo | null> {
    return safeInvoke<VstPluginInfo | null>(
      "add_vst_plugin",
      { path },
      () => null
    );
  },

  async removeVstPlugin(id: number): Promise<boolean> {
    return safeInvoke<boolean>("remove_vst_plugin", { id }, () => true);
  },

  async setVstPluginEnabled(id: number, enabled: boolean): Promise<boolean> {
    return safeInvoke<boolean>(
      "set_vst_plugin_enabled",
      { id, enabled },
      () => true
    );
  },

  async reorderVstPlugins(ids: number[]): Promise<boolean> {
    return safeInvoke<boolean>("reorder_vst_plugins", { ids }, () => true);
  },

  async setVstPluginParams(
    id: number,
    index: number,
    value: number
  ): Promise<boolean> {
    return safeInvoke<boolean>(
      "set_vst_plugin_params",
      { id, index, value },
      () => true
    );
  },

  /** Включить/выключить спектроанализатор (события `spectrum`). */
  async setSpectrumEnabled(enabled: boolean): Promise<boolean> {
    return safeInvoke<boolean>(
      "set_spectrum_enabled",
      { enabled },
      () => true
    );
  },

  /** Подписка на спектр (256 лог-бинов в дБ). Возвращает функцию отписки. */
  async onSpectrum(
    handler: (bins: number[]) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => undefined;
    return onSpectrumEvent((payload) => handler(payload.bins));
  },
};

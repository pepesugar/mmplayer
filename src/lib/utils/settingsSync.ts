import {
  EQ_FREQUENCIES,
  type AlbumSortField,
  type DspState,
  type DynamicColorScope,
  type ExportSettingsResult,
  type ImportSettingsResult,
  type LibraryViewMode,
  type RepeatMode,
  type SortDirection,
  type ThemeMode,
  type TrackSortField,
} from "$lib/types";
import { clamp, pluralize } from "$lib/utils/format";

export const SETTINGS_BACKUP_FORMAT_VERSION = 1;

export const SETTING_KEYS = {
  themeMode: "theme_mode",
  dynamicColorScope: "dynamic_color_scope",
  dspState: "dsp_state",
  playerVolume: "player_volume",
  playerShuffle: "player_shuffle",
  playerRepeat: "player_repeat",
  playerLyricsVisible: "player_lyrics_visible",
  uiSidebarExpanded: "ui_sidebar_expanded",
  uiTracksViewMode: "ui_tracks_view_mode",
  uiAlbumsViewMode: "ui_albums_view_mode",
  uiArtistsViewMode: "ui_artists_view_mode",
  uiTrackSortField: "ui_track_sort_field",
  uiTrackSortDir: "ui_track_sort_dir",
  uiAlbumSortField: "ui_album_sort_field",
  uiAlbumSortDir: "ui_album_sort_dir",
} as const;

export interface AppSettingsSnapshotInput {
  themeMode: ThemeMode;
  dynamicColorScope: DynamicColorScope;
  dsp: DspState;
  playerVolume: number;
  playerShuffle: boolean;
  playerRepeat: RepeatMode;
  playerLyricsVisible: boolean;
  sidebarExpanded: boolean;
  tracksViewMode: LibraryViewMode;
  albumsViewMode: LibraryViewMode;
  artistsViewMode: LibraryViewMode;
  trackSortField: TrackSortField;
  trackSortDir: SortDirection;
  albumSortField: AlbumSortField;
  albumSortDir: SortDirection;
}

export interface ParsedAppSettings {
  themeMode?: ThemeMode;
  dynamicColorScope?: DynamicColorScope;
  dsp?: DspState;
  playerVolume?: number;
  playerShuffle?: boolean;
  playerRepeat?: RepeatMode;
  playerLyricsVisible?: boolean;
  sidebarExpanded?: boolean;
  tracksViewMode?: LibraryViewMode;
  albumsViewMode?: LibraryViewMode;
  artistsViewMode?: LibraryViewMode;
  trackSortField?: TrackSortField;
  trackSortDir?: SortDirection;
  albumSortField?: AlbumSortField;
  albumSortDir?: SortDirection;
}

export interface BrowserSettingsBackup {
  formatVersion: number;
  appVersion: string;
  exportedAt: string;
  settings: Record<string, string>;
  folders: Array<{ path: string; recursive: boolean }>;
  eqPresets: Array<{
    name: string;
    preampDb: number;
    bands: number[];
    isDefault: boolean;
  }>;
}

const VALID_THEME_MODES = new Set<ThemeMode>(["system", "light", "dark"]);
const VALID_DYNAMIC_SCOPES = new Set<DynamicColorScope>(["accent", "full"]);
const VALID_REPEAT_MODES = new Set<RepeatMode>(["off", "all", "one"]);
const VALID_VIEW_MODES = new Set<LibraryViewMode>(["grid", "list"]);
const VALID_SORT_DIRS = new Set<SortDirection>(["asc", "desc"]);
const VALID_TRACK_SORT_FIELDS = new Set<TrackSortField>([
  "default",
  "title",
  "artistName",
  "albumTitle",
  "genre",
  "year",
  "durationMs",
]);
const VALID_ALBUM_SORT_FIELDS = new Set<AlbumSortField>([
  "title",
  "artist",
  "year",
]);

function parseBool(raw: string | undefined): boolean | undefined {
  if (raw === "true") return true;
  if (raw === "false") return false;
  return undefined;
}

function parseDspState(raw: string | undefined): DspState | undefined {
  if (!raw) return undefined;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return undefined;
    const obj = parsed as Record<string, unknown>;
    if (
      typeof obj.bypass !== "boolean" ||
      typeof obj.crossfadeSec !== "number" ||
      !Number.isFinite(obj.crossfadeSec) ||
      typeof obj.preampDb !== "number" ||
      !Number.isFinite(obj.preampDb) ||
      !Array.isArray(obj.bands) ||
      obj.bands.length !== EQ_FREQUENCIES.length
    ) {
      return undefined;
    }
    const bands: number[] = [];
    for (const val of obj.bands) {
      if (typeof val !== "number" || !Number.isFinite(val)) return undefined;
      bands.push(Math.round(clamp(val, -12, 12) * 10) / 10);
    }
    return {
      bypass: obj.bypass,
      crossfadeSec: Math.round(clamp(obj.crossfadeSec, 0, 12) * 10) / 10,
      preampDb: Math.round(clamp(obj.preampDb, -12, 12) * 10) / 10,
      bands,
    };
  } catch {
    return undefined;
  }
}

/**
 * Collects current frontend store state into a flat `settings` key-value map
 * ready to be persisted to SQLite and exported to JSON.
 */
export function collectAppSettingsSnapshot(
  input: AppSettingsSnapshotInput
): Record<string, string> {
  return {
    [SETTING_KEYS.themeMode]: input.themeMode,
    [SETTING_KEYS.dynamicColorScope]: input.dynamicColorScope,
    [SETTING_KEYS.dspState]: JSON.stringify({
      bypass: input.dsp.bypass,
      crossfadeSec: Math.round(clamp(input.dsp.crossfadeSec, 0, 12) * 10) / 10,
      preampDb: Math.round(clamp(input.dsp.preampDb, -12, 12) * 10) / 10,
      bands: input.dsp.bands.map((b) => Math.round(clamp(b, -12, 12) * 10) / 10),
    }),
    [SETTING_KEYS.playerVolume]: String(
      Math.round(clamp(input.playerVolume, 0, 1) * 1000) / 1000
    ),
    [SETTING_KEYS.playerShuffle]: String(input.playerShuffle),
    [SETTING_KEYS.playerRepeat]: input.playerRepeat,
    [SETTING_KEYS.playerLyricsVisible]: String(input.playerLyricsVisible),
    [SETTING_KEYS.uiSidebarExpanded]: String(input.sidebarExpanded),
    [SETTING_KEYS.uiTracksViewMode]: input.tracksViewMode,
    [SETTING_KEYS.uiAlbumsViewMode]: input.albumsViewMode,
    [SETTING_KEYS.uiArtistsViewMode]: input.artistsViewMode,
    [SETTING_KEYS.uiTrackSortField]: input.trackSortField,
    [SETTING_KEYS.uiTrackSortDir]: input.trackSortDir,
    [SETTING_KEYS.uiAlbumSortField]: input.albumSortField,
    [SETTING_KEYS.uiAlbumSortDir]: input.albumSortDir,
  };
}

/**
 * Parses and validates raw string key-value settings loaded from SQLite or an
 * imported JSON backup. Invalid or unknown entries are safely ignored.
 */
export function parseAppSettings(
  raw: Record<string, string>
): ParsedAppSettings {
  const out: ParsedAppSettings = {};

  const themeMode = raw[SETTING_KEYS.themeMode] as ThemeMode | undefined;
  if (themeMode && VALID_THEME_MODES.has(themeMode)) {
    out.themeMode = themeMode;
  }

  const dynamicScope = raw[SETTING_KEYS.dynamicColorScope] as
    | DynamicColorScope
    | undefined;
  if (dynamicScope && VALID_DYNAMIC_SCOPES.has(dynamicScope)) {
    out.dynamicColorScope = dynamicScope;
  }

  const dsp = parseDspState(raw[SETTING_KEYS.dspState]);
  if (dsp) {
    out.dsp = dsp;
  }

  const volumeRaw = raw[SETTING_KEYS.playerVolume];
  if (volumeRaw !== undefined) {
    const parsedVol = Number(volumeRaw);
    if (Number.isFinite(parsedVol)) {
      out.playerVolume = clamp(parsedVol, 0, 1);
    }
  }

  const shuffle = parseBool(raw[SETTING_KEYS.playerShuffle]);
  if (shuffle !== undefined) out.playerShuffle = shuffle;

  const repeat = raw[SETTING_KEYS.playerRepeat] as RepeatMode | undefined;
  if (repeat && VALID_REPEAT_MODES.has(repeat)) {
    out.playerRepeat = repeat;
  }

  const lyricsVisible = parseBool(raw[SETTING_KEYS.playerLyricsVisible]);
  if (lyricsVisible !== undefined) out.playerLyricsVisible = lyricsVisible;

  const sidebarExpanded = parseBool(raw[SETTING_KEYS.uiSidebarExpanded]);
  if (sidebarExpanded !== undefined) out.sidebarExpanded = sidebarExpanded;

  const tracksViewMode = raw[SETTING_KEYS.uiTracksViewMode] as
    | LibraryViewMode
    | undefined;
  if (tracksViewMode && VALID_VIEW_MODES.has(tracksViewMode)) {
    out.tracksViewMode = tracksViewMode;
  }

  const albumsViewMode = raw[SETTING_KEYS.uiAlbumsViewMode] as
    | LibraryViewMode
    | undefined;
  if (albumsViewMode && VALID_VIEW_MODES.has(albumsViewMode)) {
    out.albumsViewMode = albumsViewMode;
  }

  const artistsViewMode = raw[SETTING_KEYS.uiArtistsViewMode] as
    | LibraryViewMode
    | undefined;
  if (artistsViewMode && VALID_VIEW_MODES.has(artistsViewMode)) {
    out.artistsViewMode = artistsViewMode;
  }

  const trackSortField = raw[SETTING_KEYS.uiTrackSortField] as
    | TrackSortField
    | undefined;
  if (trackSortField && VALID_TRACK_SORT_FIELDS.has(trackSortField)) {
    out.trackSortField = trackSortField;
  }

  const trackSortDir = raw[SETTING_KEYS.uiTrackSortDir] as
    | SortDirection
    | undefined;
  if (trackSortDir && VALID_SORT_DIRS.has(trackSortDir)) {
    out.trackSortDir = trackSortDir;
  }

  const albumSortField = raw[SETTING_KEYS.uiAlbumSortField] as
    | AlbumSortField
    | undefined;
  if (albumSortField && VALID_ALBUM_SORT_FIELDS.has(albumSortField)) {
    out.albumSortField = albumSortField;
  }

  const albumSortDir = raw[SETTING_KEYS.uiAlbumSortDir] as
    | SortDirection
    | undefined;
  if (albumSortDir && VALID_SORT_DIRS.has(albumSortDir)) {
    out.albumSortDir = albumSortDir;
  }

  return out;
}

/**
 * Validates and parses a JSON backup file in non-Tauri (browser/dev) fallback mode.
 */
export function parseBrowserSettingsBackupJson(
  rawJson: string
): BrowserSettingsBackup {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    throw new Error("Некорректный JSON-файл настроек");
  }
  if (!parsed || typeof parsed !== "object") {
    throw new Error("Некорректная структура файла настроек");
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.formatVersion !== SETTINGS_BACKUP_FORMAT_VERSION) {
    throw new Error(
      `Неподдерживаемая версия файла настроек: ${String(obj.formatVersion ?? "неизвестна")}`
    );
  }
  const settings: Record<string, string> = {};
  if (obj.settings && typeof obj.settings === "object") {
    for (const [k, v] of Object.entries(obj.settings as Record<string, unknown>)) {
      if (k.trim() && typeof v === "string") {
        settings[k.trim()] = v;
      }
    }
  }
  return {
    formatVersion: SETTINGS_BACKUP_FORMAT_VERSION,
    appVersion: typeof obj.appVersion === "string" ? obj.appVersion : "",
    exportedAt: typeof obj.exportedAt === "string" ? obj.exportedAt : "",
    settings,
    folders: Array.isArray(obj.folders)
      ? (obj.folders as Array<{ path: string; recursive: boolean }>)
      : [],
    eqPresets: Array.isArray(obj.eqPresets)
      ? (obj.eqPresets as BrowserSettingsBackup["eqPresets"])
      : [],
  };
}

export function formatExportSummary(result: ExportSettingsResult): string {
  const parts = [
    pluralize(result.settingsCount, ["параметр", "параметра", "параметров"]),
    pluralize(result.foldersCount, ["папка", "папки", "папок"]),
  ];
  if (result.presetsCount > 0) {
    parts.push(
      pluralize(result.presetsCount, ["пресет EQ", "пресета EQ", "пресетов EQ"])
    );
  }
  return `Экспорт завершён: ${parts.join(", ")}.`;
}

export function formatImportSummary(result: ImportSettingsResult): string {
  const parts: string[] = [
    `применено ${pluralize(result.settingsCount, ["параметр", "параметра", "параметров"])}`,
  ];
  if (result.addedFolders > 0) {
    parts.push(
      `добавлено ${pluralize(result.addedFolders, ["папка", "папки", "папок"])}`
    );
  }
  if (result.existingFolders > 0) {
    parts.push(
      `уже в библиотеке: ${pluralize(result.existingFolders, ["папка", "папки", "папок"])}`
    );
  }
  if (result.importedPresets > 0) {
    parts.push(
      pluralize(result.importedPresets, [
        "пресет EQ",
        "пресета EQ",
        "пресетов EQ",
      ])
    );
  }
  if (result.skippedFolders.length > 0) {
    parts.push(
      `пропущено (не найдены на диске): ${result.skippedFolders.length}`
    );
  }
  return `Импорт завершён: ${parts.join(" · ")}.`;
}

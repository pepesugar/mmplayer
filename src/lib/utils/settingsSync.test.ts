import { describe, expect, it } from "vitest";
import {
  SETTING_KEYS,
  collectAppSettingsSnapshot,
  formatExportSummary,
  formatImportSummary,
  parseAppSettings,
  parseBrowserSettingsBackupJson,
} from "./settingsSync";

describe("settingsSync", () => {
  it("roundtrips a full application settings snapshot", () => {
    const raw = collectAppSettingsSnapshot({
      themeMode: "light",
      dynamicColorScope: "full",
      dsp: {
        bypass: false,
        crossfadeSec: 4.5,
        preampDb: -2.5,
        bands: [3, 2, 1, 0, -1, 0, 1.5, 2.5, 3, 4],
      },
      playerVolume: 0.65,
      playerShuffle: true,
      playerRepeat: "all",
      playerLyricsVisible: false,
      sidebarExpanded: true,
      tracksViewMode: "grid",
      albumsViewMode: "list",
      artistsViewMode: "list",
      trackSortField: "durationMs",
      trackSortDir: "desc",
      albumSortField: "year",
      albumSortDir: "desc",
    });

    const parsed = parseAppSettings(raw);
    expect(parsed.themeMode).toBe("light");
    expect(parsed.dynamicColorScope).toBe("full");
    expect(parsed.dsp).toEqual({
      bypass: false,
      crossfadeSec: 4.5,
      preampDb: -2.5,
      bands: [3, 2, 1, 0, -1, 0, 1.5, 2.5, 3, 4],
    });
    expect(parsed.playerVolume).toBe(0.65);
    expect(parsed.playerShuffle).toBe(true);
    expect(parsed.playerRepeat).toBe("all");
    expect(parsed.playerLyricsVisible).toBe(false);
    expect(parsed.sidebarExpanded).toBe(true);
    expect(parsed.tracksViewMode).toBe("grid");
    expect(parsed.albumsViewMode).toBe("list");
    expect(parsed.artistsViewMode).toBe("list");
    expect(parsed.trackSortField).toBe("durationMs");
    expect(parsed.trackSortDir).toBe("desc");
    expect(parsed.albumSortField).toBe("year");
    expect(parsed.albumSortDir).toBe("desc");
  });

  it("ignores invalid values and clamps numeric ranges", () => {
    const parsed = parseAppSettings({
      [SETTING_KEYS.themeMode]: "neon",
      [SETTING_KEYS.dynamicColorScope]: "everything",
      [SETTING_KEYS.playerVolume]: "2.5",
      [SETTING_KEYS.playerShuffle]: "yes",
      [SETTING_KEYS.playerRepeat]: "infinite",
      [SETTING_KEYS.dspState]: JSON.stringify({
        bypass: false,
        crossfadeSec: 99,
        preampDb: -25,
        bands: [100, -100, 0, 0, 0, 0, 0, 0, 0, 0],
      }),
      [SETTING_KEYS.uiTracksViewMode]: "table",
    });

    expect(parsed.themeMode).toBeUndefined();
    expect(parsed.dynamicColorScope).toBeUndefined();
    expect(parsed.playerVolume).toBe(1);
    expect(parsed.playerShuffle).toBeUndefined();
    expect(parsed.playerRepeat).toBeUndefined();
    expect(parsed.tracksViewMode).toBeUndefined();
    expect(parsed.dsp).toEqual({
      bypass: false,
      crossfadeSec: 12,
      preampDb: -12,
      bands: [12, -12, 0, 0, 0, 0, 0, 0, 0, 0],
    });
  });

  it("rejects corrupted DSP JSON and invalid browser backup versions", () => {
    const parsed = parseAppSettings({
      [SETTING_KEYS.dspState]: "{broken",
    });
    expect(parsed.dsp).toBeUndefined();

    expect(() => parseBrowserSettingsBackupJson("{bad")).toThrow();
    expect(() =>
      parseBrowserSettingsBackupJson(JSON.stringify({ formatVersion: 99 }))
    ).toThrow(/версия/i);

    const valid = parseBrowserSettingsBackupJson(
      JSON.stringify({
        formatVersion: 1,
        appVersion: "4.2.0",
        exportedAt: "2026-11-30T00:00:00Z",
        settings: { theme_mode: "dark" },
        folders: [{ path: "C:\\Music", recursive: true }],
        eqPresets: [],
      })
    );
    expect(valid.settings.theme_mode).toBe("dark");
    expect(valid.folders).toHaveLength(1);
  });

  it("formats export and import summaries in Russian", () => {
    const expText = formatExportSummary({
      path: "C:\\backup.json",
      settingsCount: 15,
      foldersCount: 2,
      presetsCount: 1,
    });
    expect(expText).toContain("15 параметров");
    expect(expText).toContain("2 папки");
    expect(expText).toContain("1 пресет EQ");

    const impText = formatImportSummary({
      settingsCount: 15,
      addedFolders: 1,
      existingFolders: 1,
      skippedFolders: ["D:\\Missing"],
      importedPresets: 2,
      settings: {},
    });
    expect(impText).toContain("15 параметров");
    expect(impText).toContain("добавлено 1 папка");
    expect(impText).toContain("пропущено (не найдены на диске): 1");
  });
});

import { describe, expect, it } from "vitest";
import type { TrackItem } from "$lib/types";
import { buildLibraryFromTrackItems } from "./libraryMapper";

describe("buildLibraryFromTrackItems", () => {
  it("maps available TrackItems into grouped artists, albums, tracks, and mixes", () => {
    const items: TrackItem[] = [
      {
        id: 1,
        path: "C:\\Music\\Kino\\01.flac",
        title: "Группа крови",
        artistName: "Кино",
        albumTitle: "Группа крови",
        format: "flac",
        durationMs: 285000,
        fileSize: 30_000_000,
        trackNumber: 1,
        year: 1988,
        available: true,
      },
      {
        id: 2,
        path: "C:\\Music\\Kino\\02.flac",
        title: "Спокойная ночь",
        artistName: "Кино",
        albumTitle: "Группа крови",
        format: "flac",
        durationMs: 253000,
        fileSize: 28_000_000,
        trackNumber: 2,
        year: 1988,
        available: true,
      },
      {
        id: 3,
        path: "C:\\Music\\Missing\\03.mp3",
        title: "Пропавший трек",
        artistName: "Ghost",
        albumTitle: "None",
        format: "mp3",
        durationMs: 120000,
        fileSize: 4_000_000,
        trackNumber: 1,
        year: 2020,
        available: false,
      },
    ];

    const built = buildLibraryFromTrackItems(items, new Set([1]), new Set());

    expect(built.tracks).toHaveLength(2);
    expect(built.tracks[0].isFavorite).toBe(true);
    expect(built.tracks[1].isFavorite).toBe(false);
    expect(built.artists).toHaveLength(1);
    expect(built.artists[0].trackCount).toBe(2);
    expect(built.artists[0].albumCount).toBe(1);
    expect(built.albums).toHaveLength(1);
    expect(built.albums[0].totalDurationMs).toBe(538000);
    expect(built.mixes.length).toBeGreaterThanOrEqual(2);
  });

  it("handles empty input cleanly without generating empty mixes", () => {
    const built = buildLibraryFromTrackItems([]);
    expect(built.tracks).toEqual([]);
    expect(built.albums).toEqual([]);
    expect(built.artists).toEqual([]);
    expect(built.mixes).toEqual([]);
  });
});

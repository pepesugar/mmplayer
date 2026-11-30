import { describe, expect, it, vi } from "vitest";
import type { TrackItem } from "$lib/types";
import { buildLibraryFromTrackItems } from "./libraryMapper";

function makeItem(
  id: number,
  artistName: string,
  albumTitle: string,
  coverPath: string | null = null
): TrackItem {
  return {
    id,
    path: `C:\\Music\\${id}.flac`,
    title: `Track ${id}`,
    artistName,
    albumTitle,
    format: "flac",
    durationMs: 200_000,
    fileSize: 1_000_000,
    trackNumber: null,
    year: null,
    available: true,
    coverPath,
  };
}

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
        coverPath: null,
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
        coverPath: null,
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
        coverPath: null,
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

describe("buildLibraryFromTrackItems cover resolution", () => {
  it("resolves the album cover via the injected resolver and shares it with all album tracks", () => {
    const items: TrackItem[] = [
      makeItem(1, "Кино", "Группа крови"),
      makeItem(2, "Кино", "Группа крови", "C:\\Covers\\kino.png"),
      makeItem(3, "Кино", "Группа крови"),
    ];

    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );

    expect(built.albums).toHaveLength(1);
    expect(built.albums[0].coverUrl).toBe(`asset://C:\\Covers\\kino.png`);
    expect(built.tracks.map((t) => t.albumCoverUrl)).toEqual([
      `asset://C:\\Covers\\kino.png`,
      `asset://C:\\Covers\\kino.png`,
      `asset://C:\\Covers\\kino.png`,
    ]);
  });

  it("falls back to the procedural cover when coverPath is null, resolver is missing, or resolver returns null", () => {
    const noCover = makeItem(1, "Alpha", "One");
    const withCover = makeItem(2, "Beta", "Two", "C:\\Covers\\beta.png");

    const builtNoPath = buildLibraryFromTrackItems(
      [noCover],
      new Set(),
      new Set(),
      () => "asset://unused"
    );
    expect(builtNoPath.albums[0].coverUrl).toBeTruthy();
    expect(builtNoPath.albums[0].coverUrl).toContain("data:image/svg+xml");

    const builtNoResolver = buildLibraryFromTrackItems([withCover], new Set(), new Set());
    expect(builtNoResolver.albums[0].coverUrl).toBeTruthy();
    expect(builtNoResolver.albums[0].coverUrl).toContain("data:image/svg+xml");

    const builtNullResolver = buildLibraryFromTrackItems(
      [withCover],
      new Set(),
      new Set(),
      () => null
    );
    expect(builtNullResolver.albums[0].coverUrl).toBeTruthy();
    expect(builtNullResolver.albums[0].coverUrl).toContain("data:image/svg+xml");
  });

  it("lets the first non-empty coverPath in input order win", () => {
    const items: TrackItem[] = [
      makeItem(1, "Кино", "Группа крови", "C:\\Covers\\first.png"),
      makeItem(2, "Кино", "Группа крови", "C:\\Covers\\second.png"),
    ];

    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );

    expect(built.albums).toHaveLength(1);
    expect(built.albums[0].coverUrl).toBe(`asset://C:\\Covers\\first.png`);
  });

  it("passes the raw cover path to the resolver as an argument without any filtering", () => {
    const rawPath =
      "C:\\Users\\RR\\AppData\\Roaming\\com.pepesugar.mmplayer\\covers\\art.png";
    const items: TrackItem[] = [makeItem(1, "Nujabes", "Modal Soul", rawPath)];

    const spy = vi.fn(() => "asset://spy-cover");
    const built = buildLibraryFromTrackItems(items, new Set(), new Set(), spy);

    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy).toHaveBeenCalledWith(rawPath);
    expect(built.albums[0].coverUrl).toBe("asset://spy-cover");
  });

  it("keeps artists and mixes procedural even when tracks carry cover paths", () => {
    const items: TrackItem[] = [
      makeItem(1, "Miles Davis", "Kind of Blue", "C:\\Covers\\kob.png"),
      makeItem(2, "Miles Davis", "Kind of Blue", "C:\\Covers\\kob.png"),
    ];

    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );

    expect(built.artists).toHaveLength(1);
    expect(built.artists[0].avatarUrl).toBeTruthy();
    expect(built.artists[0].avatarUrl).toContain("data:image/svg+xml");
    for (const mix of built.mixes) {
      expect(mix.coverUrl).toContain("data:image/svg+xml");
    }
    // Sanity: the album itself did get the resolved cover.
    expect(built.albums[0].coverUrl).toBe(`asset://C:\\Covers\\kob.png`);
  });
});

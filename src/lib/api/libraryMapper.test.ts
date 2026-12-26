import { describe, expect, it, vi } from "vitest";
import type { MixItem, TrackItem } from "$lib/types";
import {
  buildLibraryFromTrackItems,
  collectCollageCovers,
  mapMixItemsToMixes,
  resolvePlaylistCover,
} from "./libraryMapper";
import { INITIAL_FOLDERS } from "./mockData";

function makeItem(
  id: number,
  artistName: string,
  albumTitle: string,
  coverPath: string | null = null,
  albumId: number | null = null,
  albumArtistName: string | null = null,
  artists?: string[],
  albumArtists?: string[],
  genres?: string[]
): TrackItem {
  return {
    id,
    path: `C:\\Music\\${id}.flac`,
    title: `Track ${id}`,
    artistName,
    albumTitle,
    albumId,
    albumArtistName,
    format: "flac",
    durationMs: 200_000,
    fileSize: 1_000_000,
    trackNumber: null,
    discNumber: null,
    year: null,
    available: true,
    coverPath,
    artists,
    albumArtists,
    genres,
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
        albumId: null,
        albumArtistName: null,
        format: "flac",
        durationMs: 285000,
        fileSize: 30_000_000,
        trackNumber: 1,
        discNumber: 1,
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
        albumId: null,
        albumArtistName: null,
        format: "flac",
        durationMs: 253000,
        fileSize: 28_000_000,
        trackNumber: 2,
        discNumber: 1,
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
        albumId: null,
        albumArtistName: null,
        format: "mp3",
        durationMs: 120000,
        fileSize: 4_000_000,
        trackNumber: 1,
        discNumber: null,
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

  it("maps track genres from TrackItem.genres instead of file format", () => {
    const items = [
      makeItem(1, "Alpha", "One", null, null, null, undefined, undefined, ["Rock", "Jazz"]),
      makeItem(2, "Beta", "Two"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    expect(built.tracks[0].genre).toBe("Rock, Jazz");
    expect(built.tracks[1].genre).toBe("");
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

  it("groups tracks by DB albumId even when track artists differ (feat./compilations)", () => {
    const items: TrackItem[] = [
      makeItem(1, "Guest A", "Split Album", null, 77, "Main Artist"),
      makeItem(2, "Main Artist", "Split Album", null, 77, "Main Artist"),
      makeItem(3, "Other Artist", "Split Album", null, 88, "Main Artist"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    // Треки 1-2 с одним albumId — один альбом; трек 3 (другой albumId) — отдельный.
    expect(built.albums).toHaveLength(2);
    const mainAlbum = built.albums.find((a) => a.trackCount === 2);
    expect(mainAlbum).toBeDefined();
    expect(mainAlbum!.artistName).toBe("Main Artist");
    // Исполнители треков сохраняются в треках (статистика по трекам).
    expect(built.tracks[0].artistName).toBe("Guest A");
    expect(built.tracks[1].artistName).toBe("Main Artist");
    // Сущность исполнителя альбома создана, даже если её треков нет
    // (альбомы 77 и 88 приписаны Main Artist).
    const albumArtist = built.artists.find((a) => a.name === "Main Artist");
    expect(albumArtist).toBeDefined();
    expect(albumArtist!.albumCount).toBe(2);
  });

  it("attributes collab tracks and albums to every junction artist", () => {
    const items: TrackItem[] = [
      // Коллаборация: junction-артисты Alpha и Beta, основной — Alpha.
      makeItem(1, "Alpha, Beta", "Collab", null, 101, "Alpha", ["Alpha", "Beta"]),
      // Второй трек коллаб-альбома: только Beta в junction.
      makeItem(2, "Beta", "Collab", null, 101, "Alpha", ["Beta"]),
      // Обычный трек: fallback на artistName (artists нет, как в моках).
      makeItem(3, "Кино", "Группа крови"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    const alpha = built.artists.find((a) => a.name === "Alpha");
    const beta = built.artists.find((a) => a.name === "Beta");
    const kino = built.artists.find((a) => a.name === "Кино");
    expect(alpha).toBeDefined();
    expect(beta).toBeDefined();
    expect(kino).toBeDefined();

    // «Склеенное» имя Alpha, Beta как отдельная сущность не создаётся.
    expect(built.artists.find((a) => a.name === "Alpha, Beta")).toBeUndefined();

    // Оба участника получили коллаб-альбом (id 101) и свои треки.
    expect(alpha!.albumCount).toBe(1);
    expect(alpha!.trackCount).toBe(1);
    expect(beta!.albumCount).toBe(1);
    expect(beta!.trackCount).toBe(2);

    // Обычный трек не расширил счётчики коллаб-артистов.
    expect(kino!.trackCount).toBe(1);
    expect(kino!.albumCount).toBe(1);

    // Основной артист трека (position 0) сохраняется на треке.
    expect(built.tracks[0].artistName).toBe("Alpha, Beta");
  });

  it("shows all album artists on a collab album and shares it with every participant", () => {
    const items: TrackItem[] = [
      // Коллаб-альбом: список исполнителей альбома приходит из БД
      // (albums.album_artists, порядок тега ALBUMARTIST).
      makeItem(
        1,
        "ROSÉ, Bruno Mars",
        "APT",
        null,
        500,
        "ROSÉ",
        ["ROSÉ", "Bruno Mars"],
        ["ROSÉ", "Bruno Mars"]
      ),
      makeItem(2, "ROSÉ", "APT", null, 500, "ROSÉ", ["ROSÉ"], ["ROSÉ", "Bruno Mars"]),
      // Сольный альбом сохраняет одного исполнителя.
      makeItem(3, "Кино", "Группа крови", null, 501, "Кино", ["Кино"], ["Кино"]),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    const apt = built.albums.find((a) => a.title === "APT");
    expect(apt).toBeDefined();
    expect(apt!.artistName).toBe("ROSÉ, Bruno Mars");

    // Оба участника получили ссылку на коллаб-альбом (страница исполнителя).
    const rose = built.artists.find((a) => a.name === "ROSÉ");
    const mars = built.artists.find((a) => a.name === "Bruno Mars");
    expect(mars).toBeDefined();
    expect(rose!.albumIds).toContain(apt!.id);
    expect(mars!.albumIds).toContain(apt!.id);

    // Сольный альбом не расширяет display-имя.
    const kino = built.albums.find((a) => a.title === "Группа крови");
    expect(kino!.artistName).toBe("Кино");
  });

  it("exposes per-track artist refs in junction order for collab tracks", () => {
    const items: TrackItem[] = [
      makeItem(1, "Alpha, Beta", "Collab", null, 101, "Alpha", ["Alpha", "Beta"]),
      // Дубликат в junction (та же сущность по имени без регистра) — дедуплицируется.
      makeItem(2, "Alpha, Beta", "Collab", null, 101, "Alpha", ["Alpha", "alpha ", "Beta"]),
      // Обычный трек: artists нет (моки) — fallback на одно имя.
      makeItem(3, "Кино", "Группа крови"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    const collab = built.tracks[0].artists ?? [];
    expect(collab.map((a) => a.name)).toEqual(["Alpha", "Beta"]);
    // Ссылки указывают на реальные сущности исполнителей.
    const alpha = built.artists.find((a) => a.name === "Alpha");
    const beta = built.artists.find((a) => a.name === "Beta");
    expect(collab[0].id).toBe(alpha!.id);
    expect(collab[1].id).toBe(beta!.id);

    // Дедупликация по имени без регистра.
    expect((built.tracks[1].artists ?? []).map((a) => a.name)).toEqual([
      "Alpha",
      "Beta",
    ]);

    // Fallback: artists без junction — один ref на основного артиста.
    const solo = built.tracks[2];
    expect(solo.artists).toHaveLength(1);
    expect(solo.artists![0].name).toBe("Кино");
    expect(solo.artists![0].id).toBe(
      built.artists.find((a) => a.name === "Кино")!.id
    );
  });

  it("exposes album artist refs for collab albums only", () => {
    const items: TrackItem[] = [
      makeItem(
        1,
        "ROSÉ, Bruno Mars",
        "APT",
        null,
        500,
        "ROSÉ",
        ["ROSÉ", "Bruno Mars"],
        ["ROSÉ", "Bruno Mars"]
      ),
      makeItem(2, "ROSÉ", "APT", null, 500, "ROSÉ", ["ROSÉ"], ["ROSÉ", "Bruno Mars"]),
      // Сольный альбом: один albumArtists — refs не выставляются (один артист).
      makeItem(3, "Кино", "Группа крови", null, 501, "Кино", ["Кино"], ["Кино"]),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    const apt = built.albums.find((a) => a.title === "APT")!;
    expect(apt.artists?.map((a) => a.name)).toEqual(["ROSÉ", "Bruno Mars"]);
    const rose = built.artists.find((a) => a.name === "ROSÉ");
    const mars = built.artists.find((a) => a.name === "Bruno Mars");
    expect(apt.artists![0].id).toBe(rose!.id);
    expect(apt.artists![1].id).toBe(mars!.id);

    // Сольный альбом — без refs.
    const kino = built.albums.find((a) => a.title === "Группа крови")!;
    expect(kino.artists).toBeUndefined();
  });

  it("keeps the primary album artist display when backend album artists are absent", () => {
    // Моки/старый бэкенд без albumArtists: у альбома с гостевым треком
    // (feat./сборники) display-имя не собирается из артистов треков.
    const items: TrackItem[] = [
      makeItem(1, "Guest A", "Split Album", null, 90, "Main Artist", ["Guest A"]),
      makeItem(2, "Main Artist", "Split Album", null, 90, "Main Artist", ["Main Artist"]),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());

    const album = built.albums.find((a) => a.title === "Split Album");
    expect(album!.artistName).toBe("Main Artist");
  });

  it("keeps album identity by albumId over the artist+title key", () => {
    const items: TrackItem[] = [
      // Одинаковые исполнитель+название, но разные albumId — разные альбомы БД.
      makeItem(1, "Кино", "Группа крови", null, 10, "Кино"),
      makeItem(2, "Кино", "Группа крови", null, 11, "Кино"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());
    expect(built.albums).toHaveLength(2);
  });

  it("falls back to legacy artist+title grouping when albumId is null", () => {
    const items: TrackItem[] = [
      makeItem(1, "Кино", "Группа крови"),
      makeItem(2, "Кино", "Группа крови"),
      makeItem(3, "Другой", "Группа крови"),
    ];

    const built = buildLibraryFromTrackItems(items, new Set(), new Set());
    expect(built.albums).toHaveLength(2);
  });

  it("passes the raw cover path to the resolver as an argument without any filtering", () => {
    const rawPath =
      "C:\\Users\\User\\AppData\\Roaming\\com.pepesugar.mmplayer\\covers\\art.png";
    const items: TrackItem[] = [makeItem(1, "Nujabes", "Modal Soul", rawPath)];

    const spy = vi.fn(() => "asset://spy-cover");
    const built = buildLibraryFromTrackItems(items, new Set(), new Set(), spy);

    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy).toHaveBeenCalledWith(rawPath);
    expect(built.albums[0].coverUrl).toBe("asset://spy-cover");
  });

  it("keeps artists procedural while populating mix collage covers from resolved track covers", () => {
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
      expect(mix.coverUrls).toEqual([`asset://C:\\Covers\\kob.png`]);
      expect(mix.coverUrl).toBe(`asset://C:\\Covers\\kob.png`);
    }
    // Sanity: the album itself did get the resolved cover.
    expect(built.albums[0].coverUrl).toBe(`asset://C:\\Covers\\kob.png`);
  });
});

describe("mix collage covers (collectCollageCovers & mapMixItemsToMixes)", () => {
  it("collects up to 4 unique real cover URLs in track order and skips SVG stubs", () => {
    const items: TrackItem[] = [
      makeItem(1, "A1", "Alb1", null, 1),
      makeItem(2, "A2", "Alb2", "C:\\Covers\\c2.png", 2),
      makeItem(3, "A2", "Alb2", "C:\\Covers\\c2.png", 2),
      makeItem(4, "A3", "Alb3", "C:\\Covers\\c3.png", 3),
      makeItem(5, "A4", "Alb4", "C:\\Covers\\c4.png", 4),
      makeItem(6, "A5", "Alb5", "C:\\Covers\\c5.png", 5),
      makeItem(7, "A6", "Alb6", "C:\\Covers\\c6.png", 6),
    ];

    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );
    const trackById = new Map(built.tracks.map((t) => [t.id, t]));

    const collage = collectCollageCovers([1, 2, 3, 4, 5, 6, 7], trackById, 4);
    expect(collage).toEqual([
      "asset://C:\\Covers\\c2.png",
      "asset://C:\\Covers\\c3.png",
      "asset://C:\\Covers\\c4.png",
      "asset://C:\\Covers\\c5.png",
    ]);
  });

  it("maps backend MixItem[] with collage covers and falls back to procedural SVG when no covers exist", () => {
    const items: TrackItem[] = [
      makeItem(1, "NoCoverArtist", "NoCoverAlbum", null, 10),
      makeItem(2, "CoverA", "AlbumA", "C:\\Covers\\a.png", 11),
      makeItem(3, "CoverB", "AlbumB", "C:\\Covers\\b.png", 12),
    ];
    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );

    const backendMixes: MixItem[] = [
      {
        id: "mix-daily",
        kind: "daily",
        title: "Микс дня",
        subtitle: "Частые и похожие треки",
        genre: null,
        trackIds: [1, 2, 3],
      },
      {
        id: "mix-genre-1",
        kind: "genre",
        title: "Микс: Ambient",
        subtitle: "Микс по жанру",
        genre: "Ambient",
        trackIds: [1],
      },
    ];

    const mapped = mapMixItemsToMixes(backendMixes, built.tracks);
    expect(mapped).toHaveLength(2);

    expect(mapped[0].coverUrls).toEqual([
      "asset://C:\\Covers\\a.png",
      "asset://C:\\Covers\\b.png",
    ]);
    expect(mapped[0].coverUrl).toBe("asset://C:\\Covers\\a.png");

    expect(mapped[1].coverUrls).toEqual([]);
    expect(mapped[1].coverUrl).toContain("data:image/svg+xml");
  });

  it("resolves playlist 4-cover collage and falls back to procedural SVG when empty", () => {
    const items: TrackItem[] = [
      makeItem(1, "A1", "Alb1", "C:\\Covers\\p1.png", 1),
      makeItem(2, "A1", "Alb1", "C:\\Covers\\p1.png", 1), // duplicate album cover
      makeItem(3, "A2", "Alb2", "C:\\Covers\\p2.png", 2),
      makeItem(4, "A3", "Alb3", "C:\\Covers\\p3.png", 3),
      makeItem(5, "A4", "Alb4", "C:\\Covers\\p4.png", 4),
      makeItem(6, "A5", "Alb5", "C:\\Covers\\p5.png", 5),
    ];
    const built = buildLibraryFromTrackItems(
      items,
      new Set(),
      new Set(),
      (path) => `asset://${path}`
    );
    const trackById = new Map(built.tracks.map((t) => [t.id, t]));

    const resolved = resolvePlaylistCover("42", "Мой плейлист", [1, 2, 3, 4, 5, 6], trackById);
    expect(resolved.coverUrls).toEqual([
      "asset://C:\\Covers\\p1.png",
      "asset://C:\\Covers\\p2.png",
      "asset://C:\\Covers\\p3.png",
      "asset://C:\\Covers\\p4.png",
    ]);
    expect(resolved.coverUrl).toBe("asset://C:\\Covers\\p1.png");

    const empty = resolvePlaylistCover("43", "Пустой", [], trackById);
    expect(empty.coverUrls).toEqual([]);
    expect(empty.coverUrl).toContain("data:image/svg+xml");
  });

  it("keeps demo mock folder paths free of personal Windows usernames", () => {
    for (const folder of INITIAL_FOLDERS) {
      expect(folder.path).not.toMatch(/\\Users\\(?!User\\)[^\\]+\\/i);
    }
  });
});

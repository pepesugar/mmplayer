import { describe, expect, it, vi } from "vitest";
import type { Album, TrackItem } from "$lib/types";
import { buildLibraryFromTrackItems, makeFavoritesCover } from "$lib/api/libraryMapper";
import { LibraryStore, sortAlbums } from "./library.svelte";

function makeCollabItem(
  id: number,
  artistName: string,
  albumTitle: string,
  albumId: number,
  albumArtistName: string,
  artists: string[]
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
    coverPath: null,
    artists,
  };
}

describe("LibraryStore", () => {
  it("lists collab albums for every participating artist", () => {
    const store = new LibraryStore();
    const built = buildLibraryFromTrackItems(
      [
        makeCollabItem(1, "ROSÉ, Bruno Mars", "APT", 500, "ROSÉ", ["ROSÉ", "Bruno Mars"]),
        makeCollabItem(2, "ROSÉ", "APT", 500, "ROSÉ", ["ROSÉ"]),
        makeCollabItem(3, "Кино", "Группа крови", 501, "Кино", ["Кино"]),
      ],
      new Set(),
      new Set()
    );
    store.tracks = built.tracks;
    store.albums = built.albums;
    store.artists = built.artists;

    const apt = built.albums.find((a) => a.title === "APT")!;
    const rose = built.artists.find((a) => a.name === "ROSÉ")!;
    const mars = built.artists.find((a) => a.name === "Bruno Mars")!;

    // Совместный альбом виден и у ROSÉ, и у Bruno Mars.
    expect(store.getArtistAlbums(rose.id).map((a) => a.id)).toContain(apt.id);
    expect(store.getArtistAlbums(mars.id).map((a) => a.id)).toContain(apt.id);
    // Сольный альбом остаётся только у своего исполнителя.
    expect(
      store.getArtistAlbums(mars.id).some((a) => a.title === "Группа крови")
    ).toBe(false);
  });

  it("returns collab tracks for every participating artist and exposes album artist refs", () => {
    const store = new LibraryStore();
    const built = buildLibraryFromTrackItems(
      [
        makeCollabItem(1, "ROSÉ, Bruno Mars", "APT", 500, "ROSÉ", ["ROSÉ", "Bruno Mars"]),
        makeCollabItem(2, "ROSÉ", "APT", 500, "ROSÉ", ["ROSÉ"]),
        makeCollabItem(3, "Кино", "Группа крови", 501, "Кино", ["Кино"]),
      ],
      new Set(),
      new Set()
    );
    store.tracks = built.tracks;
    store.albums = built.albums;
    store.artists = built.artists;

    const rose = built.artists.find((a) => a.name === "ROSÉ")!;
    const mars = built.artists.find((a) => a.name === "Bruno Mars")!;

    // Совместный трек 1 виден у обоих участников; трек 2 — только у ROSÉ.
    const roseIds = store.getArtistTracks(rose.id).map((t) => t.id);
    const marsIds = store.getArtistTracks(mars.id).map((t) => t.id);
    expect(roseIds).toEqual([1, 2]);
    expect(marsIds).toEqual([1]);
  });

  it("limits recent albums to 7 sorted by addedAt descending", () => {
    const store = new LibraryStore();
    expect(store.recentAlbums.length).toBeLessThanOrEqual(7);
    for (let i = 1; i < store.recentAlbums.length; i += 1) {
      expect(
        store.recentAlbums[i - 1].addedAt >= store.recentAlbums[i].addedAt
      ).toBe(true);
    }
  });

  it("builds genre entries alphabetically with untagged tracks last", () => {
    const store = new LibraryStore();
    // Моки все с жанрами — добавляем трек без жанровых тегов.
    const untaggedTrack = { ...store.tracks[0], id: 9999, genres: [] };
    store.tracks = [...store.tracks, untaggedTrack];

    const names = store.genreEntries.map((g) => g.name);
    // «Без жанра» всегда в конце списка.
    expect(names[names.length - 1]).toBe("Без жанра");
    const tagged = names.slice(0, -1);
    expect(tagged).toEqual([...tagged].sort((a, b) => a.localeCompare(b, "ru")));
    // Счётчики совпадают с реальными треками по жанрам.
    const rock = store.genreEntries.find((g) => g.name === "Рок")!;
    expect(rock.trackCount).toBe(
      store.tracks.filter((t) => (t.genres ?? []).includes("Рок")).length
    );
    const untagged = store.genreEntries[names.length - 1];
    expect(untagged.trackCount).toBe(1);
  });

  it("builds collage covers from genre track album covers", () => {
    const store = new LibraryStore();

    // Процедурные SVG-заглушки моков не считаются реальными обложками…
    const procedural = store.genreEntries.find((g) => g.name === "Рок");
    expect(procedural?.coverUrls).toEqual([]);

    // …а реальные URL альбомов треков жанра собираются в коллаж до 4 штук.
    store.tracks = store.tracks.map((t, i) =>
      (t.genres ?? []).includes("Рок")
        ? { ...t, albumCoverUrl: `http://asset.localhost/covers/rock${i}.jpg` }
        : t
    );
    const rock = store.genreEntries.find((g) => g.name === "Рок")!;
    expect(rock.coverUrls.length).toBeGreaterThan(0);
    expect(rock.coverUrls.length).toBeLessThanOrEqual(4);

    // Только реальные обложки треков жанра, без дубликатов.
    const rockTrackCovers = new Set(
      store.tracks
        .filter((t) => (t.genres ?? []).includes("Рок"))
        .map((t) => t.albumCoverUrl)
    );
    expect(rock.coverUrls.every((c) => rockTrackCovers.has(c))).toBe(true);
    expect(new Set(rock.coverUrls).size).toBe(rock.coverUrls.length);

    // ReleaseView жанра отдаёт коллаж в модалку.
    const view = store.getReleaseView("Рок", "genre")!;
    expect(view.coverUrl).toBe(rock.coverUrls[0] ?? null);
    expect(view.coverUrls).toEqual(rock.coverUrls);
  });

  it("sorts genre entries by name and by track count with untagged last", () => {
    const store = new LibraryStore();
    const untaggedTrack = { ...store.tracks[0], id: 9999, genres: [] };
    store.tracks = [...store.tracks, untaggedTrack];

    // По названию (по умолчанию, А–Я).
    expect(store.genreSortField).toBe("name");
    expect(store.genreSortDir).toBe("asc");
    const namesAsc = store.genreEntries.map((g) => g.name);
    expect(namesAsc[namesAsc.length - 1]).toBe("Без жанра");
    const taggedAsc = namesAsc.slice(0, -1);
    expect(taggedAsc).toEqual(
      [...taggedAsc].sort((a, b) => a.localeCompare(b, "ru"))
    );

    // По числу треков — сначала популярные, «Без жанра» по-прежнему в конце.
    store.toggleGenreSort("count");
    expect(store.genreSortField).toBe("count");
    expect(store.genreSortDir).toBe("desc");
    const entries = store.genreEntries;
    expect(entries[entries.length - 1].name).toBe("Без жанра");
    const counts = entries.slice(0, -1).map((g) => g.trackCount);
    expect([...counts].sort((a, b) => b - a)).toEqual(counts);
    expect(
      entries.find((g) => g.name === "Рок")!.trackCount
    ).toBeGreaterThanOrEqual(counts[counts.length - 1] ?? 0);

    // Повторный клик — возрастание по счётчику.
    store.toggleGenreSort("count");
    expect(store.genreSortDir).toBe("asc");
    const countsAsc = store.genreEntries.slice(0, -1).map((g) => g.trackCount);
    expect(countsAsc[0]).toBeLessThanOrEqual(countsAsc[countsAsc.length - 1]);

    // Возврат к названию — сброс направления на А–Я.
    store.toggleGenreSort("name");
    expect(store.genreSortField).toBe("name");
    expect(store.genreSortDir).toBe("asc");
  });

  it("returns genre tracks and an untagged genre release view", () => {
    const store = new LibraryStore();
    const untaggedTrack = { ...store.tracks[0], id: 9999, genres: [] };
    store.tracks = [...store.tracks, untaggedTrack];

    const rockTracks = store.getGenreTracks("Рок");
    expect(rockTracks.length).toBeGreaterThan(0);
    expect(
      rockTracks.every((t) => (t.genres ?? []).includes("Рок"))
    ).toBe(true);

    // «Без жанра» — треки без жанровых тегов.
    const untagged = store.getGenreTracks("Без жанра");
    expect(untagged.map((t) => t.id)).toEqual([9999]);

    // Открытие жанра строит ReleaseView по аналогии с плейлистами.
    const view = store.getReleaseView("Рок", "genre");
    expect(view).not.toBeNull();
    expect(view!.kind).toBe("genre");
    expect(view!.title).toBe("Рок");
    expect(view!.subtitle).toBe("Жанр");
    expect(view!.tracks.map((t) => t.id)).toEqual(rockTracks.map((t) => t.id));

    // Переключение избранного для жанра — no-op (не задевает плейлисты).
    const playlistsBefore = store.playlists.map((p) => p.isFavorite);
    store.toggleReleaseFavorite("Рок", "genre");
    expect(store.playlists.map((p) => p.isFavorite)).toEqual(playlistsBefore);
  });

  it("filters and sorts tracks", () => {
    const store = new LibraryStore();
    store.searchQuery = "Кино";
    expect(store.filteredTracks.length).toBeGreaterThan(0);
    expect(store.filteredTracks.every((t) => t.artistName === "Кино")).toBe(true);

    store.searchQuery = "";
    store.toggleTrackSort("year");
    expect(store.trackSortField).toBe("year");
    expect(store.trackSortDir).toBe("asc");
    const firstYear = store.filteredTracks[0].year ?? 0;
    const lastYear = store.filteredTracks[store.filteredTracks.length - 1].year ?? 0;
    expect(firstYear).toBeLessThanOrEqual(lastYear);

    store.toggleTrackSort("durationMs");
    expect(store.trackSortField).toBe("durationMs");
    expect(store.trackSortDir).toBe("asc");
    expect(store.filteredTracks[0].durationMs).toBeLessThanOrEqual(
      store.filteredTracks[store.filteredTracks.length - 1].durationMs
    );

    store.toggleTrackSort("durationMs");
    expect(store.trackSortDir).toBe("desc");
    expect(store.filteredTracks[0].durationMs).toBeGreaterThanOrEqual(
      store.filteredTracks[store.filteredTracks.length - 1].durationMs
    );
  });

  it("toggles favorites and creates playlists with tracks", () => {
    const store = new LibraryStore();
    const target = store.tracks[0];
    const initialFav = target.isFavorite;
    store.toggleTrackFavorite(target.id);
    expect(store.getTrackById(target.id)?.isFavorite).toBe(!initialFav);

    const created = store.createPlaylist("Тестовый микс", target.id);
    expect(created).not.toBeNull();
    expect(created?.trackIds).toContain(target.id);
    expect(store.addTrackToPlaylist(created!.id, target.id)).toBe(false);
  });

  it("sorts albums by title (1-..., A-Z, А-Я), artist, and recording year", () => {
    const makeAlbum = (
      id: number,
      title: string,
      artistName: string,
      year: number | null
    ): Album => ({
      id,
      title,
      artistId: id,
      artistName,
      year,
      coverUrl: null,
      accentColor: "#888888",
      trackCount: 1,
      totalDurationMs: 180_000,
      isFavorite: false,
      addedAt: `2026-01-0${id}T00:00:00.000Z`,
    });

    const sample: Album[] = [
      makeAlbum(1, "Звезда", "Кино", 1989),
      makeAlbum(2, "boy", "2hollis", 2024),
      makeAlbum(3, "10th Symphony", "Various", null),
      makeAlbum(4, "2nd Floor", "Alpha", 2010),
      makeAlbum(5, "Ария", "Кино", 1988),
      makeAlbum(6, "Abbey Road", "The Beatles", 1969),
    ];

    // Title ascending: natural numeric (2 before 10), then A-Z, then А-Я
    const byTitleAsc = sortAlbums(sample, "title", "asc").map((a) => a.title);
    expect(byTitleAsc).toEqual([
      "2nd Floor",
      "10th Symphony",
      "Abbey Road",
      "boy",
      "Ария",
      "Звезда",
    ]);

    // Artist ascending (tie-broken by title)
    const byArtistAsc = sortAlbums(sample, "artist", "asc").map(
      (a) => `${a.artistName} — ${a.title}`
    );
    expect(byArtistAsc).toEqual([
      "2hollis — boy",
      "Alpha — 2nd Floor",
      "The Beatles — Abbey Road",
      "Various — 10th Symphony",
      "Кино — Ария",
      "Кино — Звезда",
    ]);

    // Recording year descending (newest first; null year always last)
    const byYearDesc = sortAlbums(sample, "year", "desc").map((a) => a.year);
    expect(byYearDesc).toEqual([2024, 2010, 1989, 1988, 1969, null]);

    // Recording year ascending (oldest first; null year STILL last)
    const byYearAsc = sortAlbums(sample, "year", "asc").map((a) => a.year);
    expect(byYearAsc).toEqual([1969, 1988, 1989, 2010, 2024, null]);

    // Store toggleAlbumSort defaults to desc for year and flips on repeat click
    const store = new LibraryStore();
    expect(store.albumSortField).toBe("title");
    expect(store.albumSortDir).toBe("asc");

    store.toggleAlbumSort("year");
    expect(store.albumSortField).toBe("year");
    expect(store.albumSortDir).toBe("desc");

    store.toggleAlbumSort("year");
    expect(store.albumSortDir).toBe("asc");

    store.toggleAlbumSort("artist");
    expect(store.albumSortField).toBe("artist");
    expect(store.albumSortDir).toBe("asc");
  });

  it("syncs favorite tracks and albums with the pre-seeded Favorites playlist", () => {
    const store = new LibraryStore();
    expect(store.playlists[0]?.isFavorites).toBe(true);
    expect(store.favoritesPlaylist?.id).toBe("favorites");

    // Pick a track that is not currently favorite
    const nonFavTrack = store.tracks.find((t) => !t.isFavorite)!;
    store.toggleTrackFavorite(nonFavTrack.id);
    expect(store.getTrackById(nonFavTrack.id)?.isFavorite).toBe(true);
    expect(store.favoritesPlaylist?.trackIds[0]).toBe(nonFavTrack.id);

    // Unliking removes it from the Favorites playlist
    store.toggleTrackFavorite(nonFavTrack.id);
    expect(store.getTrackById(nonFavTrack.id)?.isFavorite).toBe(false);
    expect(store.favoritesPlaylist?.trackIds).not.toContain(nonFavTrack.id);

    // Adding via playlist menu to "favorites" also marks track as favorite
    expect(store.addTrackToPlaylist("favorites", nonFavTrack.id)).toBe(true);
    expect(store.getTrackById(nonFavTrack.id)?.isFavorite).toBe(true);
    expect(store.addTrackToPlaylist("favorites", nonFavTrack.id)).toBe(false);

    // Creating a new playlist keeps Favorites first
    store.createPlaylist("После избранного");
    expect(store.playlists[0]?.isFavorites).toBe(true);
    expect(store.playlists[1]?.name).toBe("После избранного");

    // Toggling album favorite updates favoriteAlbums (newest first)
    const nonFavAlbum = store.albums.find((a) => !a.isFavorite)!;
    store.toggleReleaseFavorite(String(nonFavAlbum.id), "album");
    expect(store.favoriteAlbums[0]?.id).toBe(nonFavAlbum.id);

    store.toggleReleaseFavorite(String(nonFavAlbum.id), "album");
    expect(store.favoriteAlbums.some((a) => a.id === nonFavAlbum.id)).toBe(false);
  });

  it("updates 4-track collage covers when adding and removing tracks in custom playlists", () => {
    const store = new LibraryStore();
    // Give first 5 tracks distinct real cover URLs so collage covers populate
    store.tracks = store.tracks.map((t, i) =>
      i < 5
        ? { ...t, albumCoverUrl: `http://asset.localhost/covers/c${i + 1}.jpg` }
        : t
    );

    const [t1, t2, t3, t4, t5] = store.tracks;
    const pl = store.createPlaylist("Коллаж", t1.id)!;
    expect(pl.coverUrls).toEqual(["http://asset.localhost/covers/c1.jpg"]);

    expect(store.addTrackToPlaylist(pl.id, t2.id)).toBe(true);
    expect(store.addTrackToPlaylist(pl.id, t3.id)).toBe(true);
    expect(store.addTrackToPlaylist(pl.id, t4.id)).toBe(true);
    expect(store.addTrackToPlaylist(pl.id, t5.id)).toBe(true);

    const updated = store.playlists.find((p) => p.id === pl.id)!;
    expect(updated.coverUrls).toEqual([
      "http://asset.localhost/covers/c1.jpg",
      "http://asset.localhost/covers/c2.jpg",
      "http://asset.localhost/covers/c3.jpg",
      "http://asset.localhost/covers/c4.jpg",
    ]);
    expect(store.getReleaseView(pl.id, "playlist")?.coverUrls).toEqual(
      updated.coverUrls
    );

    // Removing the first track shifts the 5th track's cover into the 4-tile collage
    expect(store.removeTrackFromPlaylist(pl.id, t1.id)).toBe(true);
    expect(store.removeTrackFromPlaylist(pl.id, t1.id)).toBe(false);
    const afterRemove = store.playlists.find((p) => p.id === pl.id)!;
    expect(afterRemove.trackIds).toEqual([t2.id, t3.id, t4.id, t5.id]);
    expect(afterRemove.coverUrls).toEqual([
      "http://asset.localhost/covers/c2.jpg",
      "http://asset.localhost/covers/c3.jpg",
      "http://asset.localhost/covers/c4.jpg",
      "http://asset.localhost/covers/c5.jpg",
    ]);
  });

  it("pins the heart cover for the Favorites playlist and protects it", () => {
    const store = new LibraryStore();
    const fav = store.playlists[0]!;
    const favCover = makeFavoritesCover();
    expect(fav.isFavorites).toBe(true);
    // Обложка «Избранного» — фирменный градиент с сердцем, не зависит от треков.
    expect(fav.coverUrl).toBe(favCover.coverUrl);
    expect(fav.accentColor).toBe(favCover.accentColor);

    // Системный плейлист нельзя переименовать, удалить или сменить обложку.
    expect(store.renamePlaylist(fav.id, "Другое имя")).toBe(false);
    expect(store.deletePlaylist(fav.id)).toBe(false);
    expect(store.setPlaylistCover(fav.id, "C:\\tmp\\cover.jpg")).toBe(false);
    expect(store.clearPlaylistCover(fav.id)).toBe(false);
    expect(store.playlists[0]?.name).toBe("Избранное");
    expect(store.playlists[0]?.coverUrl).toBe(favCover.coverUrl);
  });

  it("renames and deletes custom playlists and keeps custom cover over collage", () => {
    const store = new LibraryStore();
    const pl = store.createPlaylist("Мой плейлист")!;
    expect(pl.customCoverUrl ?? null).toBeNull();

    // Переименование работает локально (вне Tauri — без IPC).
    expect(store.renamePlaylist(pl.id, "Новое имя")).toBe(true);
    expect(store.playlists.find((p) => p.id === pl.id)?.name).toBe("Новое имя");
    // Пустое имя не применяет переименование.
    expect(store.renamePlaylist(pl.id, "   ")).toBe(false);
    expect(store.playlists.find((p) => p.id === pl.id)?.name).toBe("Новое имя");

    // Кастомная обложка не сбрасывается при изменении состава треков.
    const withCover = {
      ...store.playlists.find((p) => p.id === pl.id)!,
      customCoverUrl: "http://asset.localhost/covers/custom.jpg",
    };
    store.playlists = store.playlists.map((p) =>
      p.id === pl.id ? withCover : p
    );
    const track = store.tracks[0];
    expect(store.addTrackToPlaylist(pl.id, track.id)).toBe(true);
    const updated = store.playlists.find((p) => p.id === pl.id)!;
    expect(updated.coverUrl).toBe("http://asset.localhost/covers/custom.jpg");
    expect(updated.trackIds).toContain(track.id);

    // Удаление убирает плейлист из стора.
    expect(store.deletePlaylist(pl.id)).toBe(true);
    expect(store.playlists.some((p) => p.id === pl.id)).toBe(false);
  });

  it("export/import are no-ops outside the Tauri runtime (no dialogs)", async () => {
    const store = new LibraryStore();
    const pl = store.createPlaylist("Экспорт тест")!;

    await expect(store.exportPlaylist(pl.id)).resolves.toBeNull();
    await expect(store.importPlaylist()).resolves.toBe(false);
    expect(store.lastImport).toBeNull();
    // Плейлист не изменился.
    expect(store.playlists.some((p) => p.id === pl.id)).toBe(true);
  });

  it("surfaces save-dialog failure instead of unhandled rejection", async () => {
    // Регрессия 7.1.1: сбой диалога сохранения раньше уходил в необработанный
    // rejection (экспорт «молчал»), теперь ошибка попадает в store.error.
    const { api } = await import("$lib/api/client");
    const spy = vi
      .spyOn(api, "pickM3uSavePath")
      .mockRejectedValue(new Error("диалог упал"));
    const store = new LibraryStore();
    const pl = store.createPlaylist("Диалог тест")!;

    await expect(store.exportPlaylist(pl.id)).resolves.toBeNull();
    expect(store.error).toBe("диалог упал");
    spy.mockRestore();
  });

  it("creates and updates playlist details (name, description, cover) with validation", async () => {
    const store = new LibraryStore();

    const emptyRes = await store.createPlaylistWithDetails({ name: "   " });
    expect(emptyRes.playlist).toBeNull();
    expect(emptyRes.error).toBeTruthy();

    const createdRes = await store.createPlaylistWithDetails({
      name: "  Ночная дорога  ",
      description: "  Спокойный синтвейв  ",
      coverImagePath: "C:\\covers\\night.jpg",
      coverPreviewUrl: "data:image/jpeg;base64,AAAA",
    });
    expect(createdRes.error).toBeNull();
    expect(createdRes.playlist).not.toBeNull();
    const created = createdRes.playlist!;
    expect(created.name).toBe("Ночная дорога");
    expect(created.description).toBe("Спокойный синтвейв");
    expect(created.customCoverUrl).toBe("data:image/jpeg;base64,AAAA");
    expect(created.coverUrl).toBe("data:image/jpeg;base64,AAAA");

    // Дубликат имени без учёта регистра отклоняется.
    const dupRes = await store.createPlaylistWithDetails({ name: "ночная дорога" });
    expect(dupRes.playlist).toBeNull();
    expect(dupRes.error).toContain("уже существует");

    // Редактирование названия, описания и сброс обложки.
    const editRes = await store.updatePlaylistDetails(created.id, {
      name: "Утренний кофе",
      description: "Лёгкий джаз",
      coverAction: "clear",
    });
    expect(editRes).toEqual({ ok: true, error: null });
    const updated = store.playlists.find((p) => p.id === created.id)!;
    expect(updated.name).toBe("Утренний кофе");
    expect(updated.description).toBe("Лёгкий джаз");
    expect(updated.customCoverUrl).toBeNull();

    // Системное «Избранное» редактировать нельзя.
    const fav = store.playlists.find((p) => p.isFavorites)!;
    const favRes = await store.updatePlaylistDetails(fav.id, {
      name: "Другое",
      description: "",
      coverAction: "keep",
    });
    expect(favRes.ok).toBe(false);
  });
});

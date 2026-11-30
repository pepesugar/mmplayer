import { describe, expect, it } from "vitest";
import { LibraryStore } from "./library.svelte";

describe("LibraryStore", () => {
  it("limits recent albums to 7 sorted by addedAt descending", () => {
    const store = new LibraryStore();
    expect(store.recentAlbums.length).toBeLessThanOrEqual(7);
    for (let i = 1; i < store.recentAlbums.length; i += 1) {
      expect(
        store.recentAlbums[i - 1].addedAt >= store.recentAlbums[i].addedAt
      ).toBe(true);
    }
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
});

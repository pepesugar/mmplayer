import { describe, expect, it } from "vitest";
import { ModalStore, shouldHideModalTopBar } from "./modal.svelte";

const svelteSources = import.meta.glob<string>("/src/**/*.svelte", {
  query: "?raw",
  import: "default",
  eager: true,
});

describe("ModalStore", () => {
  it("replaces modal content via stack and supports back navigation", () => {
    const store = new ModalStore();
    expect(store.isOpen).toBe(false);
    expect(store.canGoBack).toBe(false);

    store.openRelease("101", "album");
    expect(store.isOpen).toBe(true);
    expect(store.canGoBack).toBe(false);
    expect(store.current).toEqual({
      type: "release",
      releaseId: "101",
      kind: "album",
    });

    store.openArtist(1, "tracks");
    expect(store.canGoBack).toBe(true);
    expect(store.current).toEqual({
      type: "artist",
      artistId: 1,
      tab: "tracks",
    });

    store.setArtistTab("albums");
    expect(store.current).toEqual({
      type: "artist",
      artistId: 1,
      tab: "albums",
    });

    store.back();
    expect(store.canGoBack).toBe(false);
    expect(store.current).toEqual({
      type: "release",
      releaseId: "101",
      kind: "album",
    });

    store.close();
    expect(store.isOpen).toBe(false);
    expect(store.current).toBeNull();
  });

  it("deduplicates identical consecutive entries and switches settings tabs in place", () => {
    const store = new ModalStore();
    store.openSettings("themes");
    store.openSettings("storage");
    expect(store.stack).toHaveLength(1);
    expect(store.current).toEqual({ type: "settings", tab: "storage" });
  });

  it("preserves Favorites release tab across album drill-down and back navigation", () => {
    const store = new ModalStore();
    store.openRelease("favorites", "playlist");
    store.setReleaseTab("albums");
    expect(store.current).toEqual({
      type: "release",
      releaseId: "favorites",
      kind: "playlist",
      tab: "albums",
    });

    store.openRelease("42", "album");
    expect(store.canGoBack).toBe(true);
    store.back();
    expect(store.current).toEqual({
      type: "release",
      releaseId: "favorites",
      kind: "playlist",
      tab: "albums",
    });
  });

  it("opens track info entries and deduplicates the same track", () => {
    const store = new ModalStore();
    store.openTrackInfo(42);
    expect(store.current).toEqual({ type: "trackInfo", trackId: 42 });

    store.openTrackInfo(42);
    expect(store.stack).toHaveLength(1);

    store.openTrackInfo(43);
    expect(store.stack).toHaveLength(2);
    expect(store.current).toEqual({ type: "trackInfo", trackId: 43 });

    store.back();
    expect(store.current).toEqual({ type: "trackInfo", trackId: 42 });
  });

  it("hides floating modal top bar only when overlapping scroller scrolls down", () => {
    // Полноразмерный скроллер (Свойства трека / Настройки): top совпадает с диалогом.
    expect(shouldHideModalTopBar(0, 100, 100)).toBe(false);
    expect(shouldHideModalTopBar(12, 100, 100)).toBe(false);
    expect(shouldHideModalTopBar(13, 100, 100)).toBe(true);
    expect(shouldHideModalTopBar(180, 100, 100)).toBe(true);

    // Внутренний список ниже шапки (Релиз / Исполнитель): top ниже 56px от диалога.
    expect(shouldHideModalTopBar(240, 172, 100)).toBe(false);
  });

  it("renders every close (×) button across the app without resting background shape, showing shape only on hover", () => {
    let closeButtonsChecked = 0;

    for (const [file, source] of Object.entries(svelteSources)) {
      const buttonMatches = source.matchAll(/<button\b[\s\S]*?<\/button>/g);
      for (const match of buttonMatches) {
        const block = match[0];
        if (!block.includes('<Icon name="close"')) continue;
        closeButtonsChecked += 1;
        // Кнопка крестика не должна иметь постоянного фонового контейнера в покое.
        expect(
          block,
          `Close button in ${file} must not have resting background-color`
        ).not.toMatch(/style="[^"]*background-color\s*:/);
        // При наведении форма/подсветка должна появляться.
        expect(
          block,
          `Close button in ${file} must show hover background shape`
        ).toMatch(/hover:bg-/);
      }
    }

    expect(closeButtonsChecked).toBeGreaterThanOrEqual(10);
  });
});

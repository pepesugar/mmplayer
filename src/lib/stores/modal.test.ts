import { describe, expect, it } from "vitest";
import { ModalStore } from "./modal.svelte";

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
});

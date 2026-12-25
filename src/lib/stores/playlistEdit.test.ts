import { describe, expect, it } from "vitest";
import { PlaylistEditStore } from "./playlistEdit.svelte";

describe("PlaylistEditStore", () => {
  it("opens and closes create/edit editor modal and closes context menu", () => {
    const store = new PlaylistEditStore();
    expect(store.isOpen).toBe(false);
    expect(store.editor).toBeNull();

    store.open("pl-1");
    expect(store.isOpen).toBe(true);
    expect(store.playlistId).toBe("pl-1");

    store.openEdit("pl-1");
    expect(store.isOpen).toBe(false);
    expect(store.editor).toEqual({ mode: "edit", playlistId: "pl-1" });

    store.closeEditor();
    expect(store.editor).toBeNull();

    store.open("pl-2");
    store.openCreate();
    expect(store.isOpen).toBe(false);
    expect(store.editor).toEqual({ mode: "create" });

    store.closeEditor();
    expect(store.editor).toBeNull();
  });

  it("handles delete confirmation lifecycle independently", () => {
    const store = new PlaylistEditStore();
    store.open("pl-5");
    store.requestDelete("pl-5");
    expect(store.isOpen).toBe(false);
    expect(store.confirmDeleteFor).toBe("pl-5");

    store.closeDelete();
    expect(store.confirmDeleteFor).toBeNull();
  });
});

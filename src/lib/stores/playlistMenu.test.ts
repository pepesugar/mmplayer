import { describe, expect, it } from "vitest";
import {
  computePlaylistMenuPosition,
  estimatePlaylistMenuHeight,
  PLAYLIST_MENU_WIDTH,
  PlaylistMenuStore,
} from "./playlistMenu.svelte";

describe("estimatePlaylistMenuHeight", () => {
  it("scales with playlist count and caps at scrollable list max", () => {
    const empty = estimatePlaylistMenuHeight(0);
    const two = estimatePlaylistMenuHeight(2);
    const ten = estimatePlaylistMenuHeight(10);
    const fifty = estimatePlaylistMenuHeight(50);

    expect(two).toBeGreaterThan(empty);
    expect(ten).toBeGreaterThan(two);
    expect(fifty).toBe(ten);
  });
});

describe("computePlaylistMenuPosition", () => {
  it("opens directly below button when there is enough vertical room", () => {
    const pos = computePlaylistMenuPosition(
      "button",
      { left: 600, top: 100, right: 640, bottom: 140 },
      1280,
      720,
      210
    );
    expect(pos).toEqual({
      left: 640 - PLAYLIST_MENU_WIDTH,
      top: 148,
      flippedUp: false,
    });
  });

  it("flips tightly above button using actual panel height when near bottom edge", () => {
    const panelHeight = 210;
    const pos = computePlaylistMenuPosition(
      "button",
      { left: 800, top: 620, right: 840, bottom: 660 },
      1280,
      720,
      panelHeight
    );
    expect(pos.flippedUp).toBe(true);
    expect(pos.top).toBe(620 - 8 - panelHeight);
    expect(pos.left).toBe(840 - PLAYLIST_MENU_WIDTH);
  });

  it("clamps horizontal position inside viewport margins", () => {
    const nearLeft = computePlaylistMenuPosition(
      "button",
      { left: 10, top: 100, right: 50, bottom: 140 },
      1280,
      720,
      200
    );
    expect(nearLeft.left).toBe(12);

    const nearRight = computePlaylistMenuPosition(
      "replace",
      { left: 1200, top: 200, right: 1200, bottom: 200 },
      1280,
      720,
      200
    );
    expect(nearRight.left).toBe(1280 - PLAYLIST_MENU_WIDTH - 12);
  });

  it("replaces context menu in place and clamps only if panel exceeds viewport", () => {
    const normal = computePlaylistMenuPosition(
      "replace",
      { left: 420, top: 180, right: 420, bottom: 180 },
      1280,
      720,
      220
    );
    expect(normal).toEqual({ left: 420, top: 180, flippedUp: false });

    const nearBottom = computePlaylistMenuPosition(
      "replace",
      { left: 420, top: 600, right: 420, bottom: 600 },
      1280,
      720,
      220
    );
    expect(nearBottom).toEqual({
      left: 420,
      top: 720 - 220 - 12,
      flippedUp: false,
    });
  });
});

describe("PlaylistMenuStore", () => {
  it("supports miniplayer, replace, and button placement modes", () => {
    const store = new PlaylistMenuStore();
    expect(store.isOpen).toBe(false);

    store.openFromMiniPlayer(42);
    expect(store.isOpen).toBe(true);
    expect(store.trackId).toBe(42);
    expect(store.placement).toBe("miniplayer");

    store.openReplacingMenu(7, 510, 260);
    expect(store.trackId).toBe(7);
    expect(store.placement).toBe("replace");
    expect(store.anchorRect).toEqual({ left: 510, top: 260, right: 510, bottom: 260 });

    const fakeEvent = {
      clientX: 300,
      clientY: 200,
      currentTarget: {
        getBoundingClientRect: () => ({
          left: 290,
          top: 190,
          right: 330,
          bottom: 230,
        }),
      },
    } as unknown as MouseEvent;

    store.open(99, fakeEvent);
    expect(store.trackId).toBe(99);
    expect(store.placement).toBe("button");
    expect(store.anchorRect).toEqual({ left: 290, top: 190, right: 330, bottom: 230 });

    store.close();
    expect(store.isOpen).toBe(false);
    expect(store.trackId).toBeNull();
  });

  it("supports back navigation callback when replacing track context menu", () => {
    const store = new PlaylistMenuStore();
    let returned = false;

    store.openReplacingMenu(15, 400, 220, () => {
      returned = true;
    });
    expect(store.canGoBack).toBe(true);

    store.goBack();
    expect(returned).toBe(true);
    expect(store.isOpen).toBe(false);
    expect(store.canGoBack).toBe(false);

    store.openFromMiniPlayer(15);
    expect(store.canGoBack).toBe(false);
  });
});

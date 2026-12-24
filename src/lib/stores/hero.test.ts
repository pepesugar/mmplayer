import { describe, expect, it } from "vitest";
import { HeroTransitionStore } from "./hero.svelte";

function makeMockElement(rect: {
  left: number;
  top: number;
  width: number;
  height: number;
}): HTMLElement {
  return {
    getBoundingClientRect: () => ({
      ...rect,
      right: rect.left + rect.width,
      bottom: rect.top + rect.height,
      x: rect.left,
      y: rect.top,
      toJSON: () => rect,
    }),
  } as unknown as HTMLElement;
}

describe("HeroTransitionStore", () => {
  it("captures a source cover and launches an expand flight when matching target mounts", () => {
    const store = new HeroTransitionStore();
    const sourceEl = makeMockElement({ left: 24, top: 640, width: 48, height: 48 });
    const targetEl = makeMockElement({ left: 160, top: 120, width: 380, height: 380 });

    store.captureSource("player:fullscreen", sourceEl, {
      coverUrl: "cover://1",
      placeholderIcon: "album",
      circular: false,
      alt: "Album",
    });
    expect(store.hasPending("player:fullscreen")).toBe(true);
    expect(store.isExpandActive()).toBe(true);
    expect(store.isTargetHidden("player:fullscreen")).toBe(true);
    expect(store.activeFlight).toBeNull();

    const cleanup = store.registerTarget("player:fullscreen", targetEl, {
      coverUrl: "cover://1",
      placeholderIcon: "album",
      circular: false,
      alt: "Album",
    });

    expect(store.hasPending("player:fullscreen")).toBe(false);
    expect(store.isExpandActive()).toBe(true);
    expect(store.activeFlight).not.toBeNull();
    expect(store.activeFlight?.direction).toBe("expand");
    expect(store.activeFlight?.fromRect).toEqual({
      left: 24,
      top: 640,
      width: 48,
      height: 48,
    });
    expect(store.activeFlight?.toRect).toEqual({
      left: 160,
      top: 120,
      width: 380,
      height: 380,
    });
    expect(store.isCoverHidden("player:fullscreen")).toBe(true);
    expect(store.isTargetHidden("player:fullscreen")).toBe(true);
    expect(store.isCoverHidden("release:album:1")).toBe(false);

    store.completeFlight(store.activeFlight!.id);
    expect(store.activeFlight).toBeNull();
    // Source cover stays hidden while destination is mounted & displaying it,
    // whereas the destination cover itself is now visible.
    expect(store.isTargetHidden("player:fullscreen")).toBe(false);
    expect(store.isCoverHidden("player:fullscreen")).toBe(true);

    cleanup();
    expect(store.isCoverHidden("player:fullscreen")).toBe(false);
  });

  it("hides source cover immediately on capture and restores it only after target unmounts", () => {
    const store = new HeroTransitionStore();
    const sourceEl = makeMockElement({ left: 16, top: 16, width: 160, height: 160 });
    const targetEl = makeMockElement({ left: 200, top: 100, width: 256, height: 256 });

    store.captureSource("release:album:42", sourceEl, {
      coverUrl: "cover://42",
      alt: "boy",
    });
    expect(store.isCoverHidden("release:album:42")).toBe(true);
    expect(store.isTargetHidden("release:album:42")).toBe(true);

    const cleanup = store.registerTarget("release:album:42", targetEl, {
      coverUrl: "cover://42",
      alt: "boy",
    });
    store.completeFlight(store.activeFlight!.id);

    expect(store.isTargetHidden("release:album:42")).toBe(false);
    expect(store.isCoverHidden("release:album:42")).toBe(true);

    // Calling cleanup twice is idempotent and restores source visibility.
    cleanup();
    cleanup();
    expect(store.isCoverHidden("release:album:42")).toBe(false);
  });

  it("ignores mismatched keys and zero-size elements safely", () => {
    const store = new HeroTransitionStore();
    const zeroEl = makeMockElement({ left: 0, top: 0, width: 0, height: 0 });
    store.captureSource("release:album:1", zeroEl, { coverUrl: null });
    expect(store.hasPending()).toBe(false);

    const sourceEl = makeMockElement({ left: 10, top: 10, width: 120, height: 120 });
    const otherTargetEl = makeMockElement({ left: 200, top: 80, width: 256, height: 256 });
    store.captureSource("release:album:1", sourceEl, { coverUrl: "cover://a" });

    const cleanup = store.registerTarget("release:album:2", otherTargetEl, {
      coverUrl: "cover://b",
    });
    expect(store.activeFlight).toBeNull();

    store.reset();
    expect(store.hasPending()).toBe(false);
    cleanup();
  });

  it("preserves collage coverUrls across expand and collapse flights for mixes", () => {
    const store = new HeroTransitionStore();
    const sourceEl = makeMockElement({ left: 24, top: 80, width: 220, height: 220 });
    const targetEl = makeMockElement({ left: 180, top: 140, width: 256, height: 256 });
    const collage = ["cover://1", "cover://2", "cover://3", "cover://4"];

    store.captureSource("release:mix:mix-daily", sourceEl, {
      coverUrl: collage[0],
      coverUrls: collage,
      placeholderIcon: "album",
      circular: false,
      alt: "Микс дня",
    });

    const cleanup = store.registerTarget("release:mix:mix-daily", targetEl, {
      coverUrl: collage[0],
      coverUrls: collage,
      placeholderIcon: "album",
      circular: false,
      alt: "Микс дня",
    });

    expect(store.activeFlight?.direction).toBe("expand");
    expect(store.activeFlight?.meta.coverUrls).toEqual(collage);
    store.completeFlight(store.activeFlight!.id);

    // Имитируем минимальное DOM-окружение для проверки обратного полёта (collapse).
    const prevDocument = globalThis.document;
    const prevWindow = globalThis.window;
    const prevCss = globalThis.CSS;
    try {
      (globalThis as unknown as { CSS: { escape: (s: string) => string } }).CSS = {
        escape: (s: string) => s,
      };
      (globalThis as unknown as { window: unknown }).window = {
        innerWidth: 1920,
        innerHeight: 1080,
        matchMedia: () => ({ matches: false }),
        getComputedStyle: () => ({
          borderRadius: "12px",
          overflowX: "visible",
          overflowY: "visible",
        }),
      };
      (globalThis as unknown as { document: unknown }).document = {
        documentElement: {},
        querySelector: () => sourceEl,
      };

      const started = store.startReturnFlight("release:mix:mix-daily");
      expect(started).toBe(true);
      expect(store.activeFlight?.direction).toBe("collapse");
      expect(store.activeFlight?.meta.coverUrls).toEqual(collage);
    } finally {
      (globalThis as unknown as { document: unknown }).document = prevDocument;
      (globalThis as unknown as { window: unknown }).window = prevWindow;
      (globalThis as unknown as { CSS: unknown }).CSS = prevCss;
      cleanup();
    }
  });

  it("falls back to pending source coverUrls when target omits or passes empty coverUrls", () => {
    const store = new HeroTransitionStore();
    const sourceEl = makeMockElement({ left: 24, top: 80, width: 220, height: 220 });
    const targetEl = makeMockElement({ left: 180, top: 140, width: 256, height: 256 });
    const collage = ["cover://a", "cover://b", "cover://c", "cover://d"];

    store.captureSource("release:mix:mix-weekly", sourceEl, {
      coverUrl: collage[0],
      coverUrls: collage,
      alt: "Открытия недели",
    });

    const cleanup = store.registerTarget("release:mix:mix-weekly", targetEl, {
      coverUrl: collage[0],
      coverUrls: [],
      alt: "Открытия недели",
    });

    expect(store.activeFlight?.meta.coverUrls).toEqual(collage);
    cleanup();
  });
});

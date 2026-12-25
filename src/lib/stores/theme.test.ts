import { afterEach, describe, expect, it, vi } from "vitest";
import { clearCoverAccentCache } from "$lib/theme/coverAccent";
import { DEFAULT_SEED_HEX } from "$lib/theme/m3";
import { ThemeStore } from "./theme.svelte";

afterEach(() => {
  clearCoverAccentCache();
});

describe("ThemeStore.setSeedFromCover", () => {
  it("keeps the generated fallback color when the album has no real cover", async () => {
    const store = new ThemeStore();
    const extractor = vi.fn(async () => "#112233");

    const fromNull = await store.setSeedFromCover(null, "#D85C5C", extractor);
    expect(fromNull).toBe("#D85C5C");
    expect(store.seedHex).toBe("#D85C5C");

    const fromSvg = await store.setSeedFromCover(
      "data:image/svg+xml;utf8,%3Csvg/%3E",
      "#4A8FD6",
      extractor
    );
    expect(fromSvg).toBe("#4A8FD6");
    expect(store.seedHex).toBe("#4A8FD6");
    expect(extractor).not.toHaveBeenCalled();
  });

  it("applies extracted accent color when album has a real cover", async () => {
    const store = new ThemeStore();
    const extractor = vi.fn(async () => "#2E9E6B");

    const result = await store.setSeedFromCover(
      "http://asset.localhost/covers/real.jpg",
      "#D99B26",
      extractor
    );

    expect(extractor).toHaveBeenCalledWith(
      "http://asset.localhost/covers/real.jpg",
      expect.objectContaining({ signal: expect.any(AbortSignal) })
    );
    expect(result).toBe("#2E9E6B");
    expect(store.seedHex).toBe("#2E9E6B");
  });

  it("keeps the generated fallback color when extraction fails or returns null", async () => {
    const store = new ThemeStore();
    const extractor = vi.fn(async () => null);

    const result = await store.setSeedFromCover(
      "http://asset.localhost/covers/monochrome.jpg",
      "#A864B8",
      extractor
    );

    expect(result).toBe("#A864B8");
    expect(store.seedHex).toBe("#A864B8");
  });

  it("ignores stale async extraction results when track switches rapidly", async () => {
    const store = new ThemeStore();

    let resolveSlow!: (value: string | null) => void;
    const slowPromise = new Promise<string | null>((resolve) => {
      resolveSlow = resolve;
    });

    const slowExtraction = store.setSeedFromCover(
      "http://asset.localhost/covers/slow.jpg",
      "#D85C5C",
      () => slowPromise
    );

    // Immediately switch to a track with no real cover (generated color)
    await store.setSeedFromCover(
      "data:image/svg+xml;utf8,<svg/>",
      "#4EA16C"
    );
    expect(store.seedHex).toBe("#4EA16C");

    // Stale slow extraction finishes later — must NOT overwrite current theme
    resolveSlow("#FF0000");
    await slowExtraction;
    expect(store.seedHex).toBe("#4EA16C");
  });

  it("cancels in-flight cover extraction when setSeedHex is called directly", async () => {
    const store = new ThemeStore();

    let resolveSlow!: (value: string | null) => void;
    const slowPromise = new Promise<string | null>((resolve) => {
      resolveSlow = resolve;
    });

    const pending = store.setSeedFromCover(
      "http://asset.localhost/covers/slow2.jpg",
      "#D85C5C",
      () => slowPromise
    );

    store.setSeedHex("#5C6BC0");
    expect(store.seedHex).toBe("#5C6BC0");

    resolveSlow("#00FF00");
    await pending;
    expect(store.seedHex).toBe("#5C6BC0");
  });

  it("falls back to DEFAULT_SEED_HEX when both cover and fallback are missing", async () => {
    const store = new ThemeStore();
    const result = await store.setSeedFromCover(null, null);
    expect(result).toBe(DEFAULT_SEED_HEX);
    expect(store.seedHex).toBe(DEFAULT_SEED_HEX);
  });

  it("switches theme color only once (without flashing intermediate fallback) when changing to a real cover", async () => {
    const store = new ThemeStore();
    store.setSeedHex("#111111");

    const applySpy = vi.spyOn(store, "apply");
    let resolveAccent!: (value: string | null) => void;
    const pendingAccent = new Promise<string | null>((resolve) => {
      resolveAccent = resolve;
    });

    const promise = store.setSeedFromCover(
      "http://asset.localhost/covers/next-album.jpg",
      "#D85C5C",
      () => pendingAccent
    );

    // While extraction is in flight, theme MUST keep previous seed and NOT flash fallback
    expect(store.seedHex).toBe("#111111");
    expect(applySpy).not.toHaveBeenCalled();

    resolveAccent("#2E9E6B");
    const result = await promise;

    expect(result).toBe("#2E9E6B");
    expect(store.seedHex).toBe("#2E9E6B");
    expect(applySpy).toHaveBeenCalledTimes(1);
  });

  it("aborts superseded extraction signals when switching tracks rapidly", async () => {
    const store = new ThemeStore();
    const signals: Array<AbortSignal | undefined> = [];

    const extractor = vi.fn(
      (
        url: string | null | undefined,
        options?: { signal?: AbortSignal }
      ) => {
        signals.push(options?.signal);
        return new Promise<string | null>((resolve) => {
          if (url?.endsWith("third.jpg")) {
            resolve("#33AA77");
          } else {
            options?.signal?.addEventListener("abort", () => resolve(null), {
              once: true,
            });
          }
        });
      }
    );

    const p1 = store.setSeedFromCover(
      "http://asset.localhost/covers/first.jpg",
      "#111111",
      extractor
    );
    const p2 = store.setSeedFromCover(
      "http://asset.localhost/covers/second.jpg",
      "#222222",
      extractor
    );
    const p3 = store.setSeedFromCover(
      "http://asset.localhost/covers/third.jpg",
      "#333333",
      extractor
    );

    await Promise.all([p1, p2, p3]);
    expect(signals[0]?.aborted).toBe(true);
    expect(signals[1]?.aborted).toBe(true);
    expect(signals[2]?.aborted).toBe(false);
    expect(store.seedHex).toBe("#33AA77");
  });

  it("prefetches upcoming cover accent and cancels superseded prefetch", async () => {
    const store = new ThemeStore();
    const calls: string[] = [];
    const signals: Array<AbortSignal | undefined> = [];

    const extractor = vi.fn(
      (
        url: string | null | undefined,
        options?: { signal?: AbortSignal }
      ) => {
        calls.push(url ?? "");
        signals.push(options?.signal);
        return Promise.resolve("#4488CC");
      }
    );

    // Debounced prefetch superseded before timer fires must never invoke extractor
    store.prefetchCover(
      "http://asset.localhost/covers/skipped.jpg",
      extractor,
      500
    );
    store.prefetchCover(
      "http://asset.localhost/covers/next.jpg",
      extractor,
      0
    );

    expect(calls).toEqual(["http://asset.localhost/covers/next.jpg"]);
    expect(signals[0]?.aborted).toBe(false);

    store.cancelPendingExtractions();
    expect(signals[0]?.aborted).toBe(true);
  });
});

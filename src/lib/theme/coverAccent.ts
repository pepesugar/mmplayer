import {
  Hct,
  QuantizerCelebi,
  Score,
  argbFromHex,
  argbFromRgb,
  hexFromArgb,
} from "@material/material-color-utilities";
import type { AmbientPalette } from "$lib/types";

export const MAX_SAMPLE_DIMENSION = 32;
export const DEFAULT_ACCENT_CACHE_LIMIT = 256;
export const DEFAULT_IMAGE_LOAD_TIMEOUT_MS = 4000;
const QUANTIZER_MAX_COLORS = 128;
const NO_COLOR_SENTINEL = 0;
const DEFAULT_AMBIENT_FALLBACK = "#8C7AE6";

export interface CoverAccentLoadOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
}

interface InFlightEntry {
  promise: Promise<string[] | null>;
  controller: AbortController;
  refCount: number;
}

/**
 * Bounded LRU in-memory cache of resolved cover palettes (1..3 ranked hex
 * colors) by cover URL.
 * `null` means extraction produced no usable chromatic color or failed,
 * so the caller should keep the album's generated fallback color.
 */
const accentCache = new Map<string, string[] | null>();
const inFlightRequests = new Map<string, InFlightEntry>();
let accentCacheLimit = DEFAULT_ACCENT_CACHE_LIMIT;
let sharedSampleCanvas: HTMLCanvasElement | null = null;

function readCachedPalette(coverUrl: string): string[] | null | undefined {
  if (!accentCache.has(coverUrl)) return undefined;
  const value = accentCache.get(coverUrl) ?? null;
  // Refresh LRU recency
  accentCache.delete(coverUrl);
  accentCache.set(coverUrl, value);
  return value;
}

function writeCachedPalette(coverUrl: string, value: string[] | null): void {
  if (accentCache.has(coverUrl)) {
    accentCache.delete(coverUrl);
  }
  accentCache.set(coverUrl, value);
  while (accentCache.size > accentCacheLimit) {
    const oldestKey = accentCache.keys().next().value;
    if (oldestKey === undefined) break;
    accentCache.delete(oldestKey);
  }
}

function getSharedSampleCanvas(
  width: number,
  height: number
): HTMLCanvasElement {
  if (!sharedSampleCanvas) {
    sharedSampleCanvas = document.createElement("canvas");
  }
  sharedSampleCanvas.width = width;
  sharedSampleCanvas.height = height;
  return sharedSampleCanvas;
}

/**
 * Returns true when `coverUrl` points to a real cover image (asset://, http(s)://,
 * blob:, or raster data: URI) rather than a missing cover or a procedural SVG stub.
 */
export function isRealAlbumCoverUrl(
  coverUrl: string | null | undefined
): coverUrl is string {
  if (!coverUrl) return false;
  const trimmed = coverUrl.trim();
  if (trimmed.length === 0) return false;
  if (trimmed.toLowerCase().startsWith("data:image/svg+xml")) {
    return false;
  }
  return true;
}

/**
 * Computes downscaled canvas dimensions so QuantizerCelebi runs in a few
 * milliseconds even for high-resolution (e.g. 3000×3000) album covers.
 */
export function computeSampleSize(
  width: number,
  height: number,
  maxDimension = MAX_SAMPLE_DIMENSION
): { width: number; height: number } {
  if (width <= 0 || height <= 0 || maxDimension <= 0) {
    return { width: 0, height: 0 };
  }
  const longest = Math.max(width, height);
  if (longest <= maxDimension) {
    return { width: Math.round(width), height: Math.round(height) };
  }
  const scale = maxDimension / longest;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

/**
 * Extracts up to `desired` ranked chromatic hex colors from raw RGBA pixel bytes
 * using Google's QuantizerCelebi + Score pipeline.
 *
 * Returns an empty array if there are no opaque pixels or if the image is purely
 * achromatic (grayscale/black/white).
 */
export function extractPaletteFromImageBytes(
  imageBytes: Uint8ClampedArray | Uint8Array | readonly number[],
  desired = 3
): string[] {
  const pixels: number[] = [];
  for (let i = 0; i + 3 < imageBytes.length; i += 4) {
    const a = imageBytes[i + 3];
    if (a < 255) continue;
    const r = imageBytes[i];
    const g = imageBytes[i + 1];
    const b = imageBytes[i + 2];
    pixels.push(argbFromRgb(r, g, b));
  }

  if (pixels.length === 0) {
    return [];
  }

  const quantized = QuantizerCelebi.quantize(pixels, QUANTIZER_MAX_COLORS);
  if (quantized.size === 0) {
    return [];
  }

  const ranked = Score.score(quantized, {
    desired: Math.max(1, desired),
    fallbackColorARGB: NO_COLOR_SENTINEL,
    filter: true,
  });

  const unique: string[] = [];
  for (const argb of ranked) {
    if (argb === NO_COLOR_SENTINEL) continue;
    const hex = hexFromArgb(argb);
    if (!unique.includes(hex)) {
      unique.push(hex);
    }
  }
  return unique;
}

/**
 * Extracts the best Material Design 3 seed hex color from raw RGBA pixel bytes
 * using Google's QuantizerCelebi + Score pipeline.
 *
 * Returns `null` if there are no opaque pixels or if the image is purely
 * achromatic (grayscale/black/white) and yields no suitable theme accent.
 */
export function extractAccentFromImageBytes(
  imageBytes: Uint8ClampedArray | Uint8Array | readonly number[]
): string | null {
  return extractPaletteFromImageBytes(imageBytes, 1)[0] ?? null;
}

function tuneAmbientHex(
  hex: string,
  hueShiftDeg = 0,
  targetTone = 48
): string {
  let argb: number;
  try {
    argb = argbFromHex(hex);
  } catch {
    argb = argbFromHex(DEFAULT_AMBIENT_FALLBACK);
  }
  const hct = Hct.fromInt(argb);
  const hue = (hct.hue + hueShiftDeg + 360) % 360;
  const chroma = Math.max(28, Math.min(72, hct.chroma));
  return hexFromArgb(Hct.from(hue, chroma, targetTone).toInt());
}

/**
 * Builds a rich 3-color ambient tuple for the fullscreen player's living
 * background from 0..3 extracted cover colors plus a fallback hex.
 */
export function harmonizeAmbientPalette(
  extractedColors: readonly string[] | null | undefined,
  fallbackHex: string | null | undefined
): AmbientPalette {
  const safeFallback =
    fallbackHex && fallbackHex.startsWith("#")
      ? fallbackHex
      : DEFAULT_AMBIENT_FALLBACK;
  const colors = (extractedColors ?? []).filter((c) => c.startsWith("#"));

  if (colors.length >= 3) {
    return [
      tuneAmbientHex(colors[0], 0, 50),
      tuneAmbientHex(colors[1], 0, 44),
      tuneAmbientHex(colors[2], 0, 54),
    ];
  }
  if (colors.length === 2) {
    return [
      tuneAmbientHex(colors[0], 0, 50),
      tuneAmbientHex(colors[1], 0, 44),
      tuneAmbientHex(colors[0], 34, 54),
    ];
  }
  const base = colors[0] ?? safeFallback;
  return [
    tuneAmbientHex(base, 0, 50),
    tuneAmbientHex(base, 32, 42),
    tuneAmbientHex(base, -28, 56),
  ];
}

/**
 * Synchronous lookup in the cover palette cache.
 * Returns `undefined` on cache miss, `null` if extraction previously failed or
 * found no chromatic color, or the cached array of 1..3 hex strings.
 */
export function getCachedCoverPalette(
  coverUrl: string | null | undefined
): string[] | null | undefined {
  if (!isRealAlbumCoverUrl(coverUrl)) return undefined;
  return readCachedPalette(coverUrl);
}

/**
 * Synchronous lookup in the accent cache.
 * Returns `undefined` on cache miss, `null` if extraction previously failed or
 * found no chromatic color, or the cached `#rrggbb` hex string.
 */
export function getCachedCoverAccent(
  coverUrl: string | null | undefined
): string | null | undefined {
  const cached = getCachedCoverPalette(coverUrl);
  if (cached === undefined) return undefined;
  return cached?.[0] ?? null;
}

/**
 * Sets the maximum number of entries kept in the in-memory LRU cache.
 * Primarily used by unit tests; resets to `DEFAULT_ACCENT_CACHE_LIMIT` on clear.
 */
export function setCoverAccentCacheLimit(limit: number): void {
  accentCacheLimit = Math.max(1, Math.floor(limit));
  while (accentCache.size > accentCacheLimit) {
    const oldestKey = accentCache.keys().next().value;
    if (oldestKey === undefined) break;
    accentCache.delete(oldestKey);
  }
}

/** Clears the in-memory cover accent/palette cache (primarily for tests). */
export function clearCoverAccentCache(): void {
  for (const entry of inFlightRequests.values()) {
    entry.controller.abort();
  }
  accentCache.clear();
  inFlightRequests.clear();
  accentCacheLimit = DEFAULT_ACCENT_CACHE_LIMIT;
}

export type ImageBytesLoader = (
  coverUrl: string,
  options?: CoverAccentLoadOptions
) => Promise<Uint8ClampedArray | null>;

function loadImageBytesViaCanvas(
  coverUrl: string,
  options?: CoverAccentLoadOptions
): Promise<Uint8ClampedArray | null> {
  if (
    typeof document === "undefined" ||
    typeof Image === "undefined" ||
    options?.signal?.aborted
  ) {
    return Promise.resolve(null);
  }

  const signal = options?.signal;
  const timeoutMs = options?.timeoutMs ?? DEFAULT_IMAGE_LOAD_TIMEOUT_MS;

  return new Promise<Uint8ClampedArray | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";

    let settled = false;
    let timeoutId: ReturnType<typeof setTimeout> | null = null;

    const cleanup = () => {
      img.onload = null;
      img.onerror = null;
      if (timeoutId !== null) {
        clearTimeout(timeoutId);
        timeoutId = null;
      }
      signal?.removeEventListener("abort", onAbort);
    };

    const finish = (bytes: Uint8ClampedArray | null, cancelSrc = false) => {
      if (settled) return;
      settled = true;
      cleanup();
      if (cancelSrc) {
        img.src = "";
      }
      resolve(bytes);
    };

    const onAbort = () => {
      finish(null, true);
    };

    if (signal) {
      if (signal.aborted) {
        finish(null);
        return;
      }
      signal.addEventListener("abort", onAbort, { once: true });
    }

    if (timeoutMs > 0) {
      timeoutId = setTimeout(() => {
        finish(null, true);
      }, timeoutMs);
    }

    img.onload = () => {
      if (settled || signal?.aborted) {
        finish(null, true);
        return;
      }
      try {
        const naturalWidth = img.naturalWidth || img.width;
        const naturalHeight = img.naturalHeight || img.height;
        const target = computeSampleSize(naturalWidth, naturalHeight);
        if (target.width === 0 || target.height === 0) {
          finish(null);
          return;
        }

        const canvas = getSharedSampleCanvas(target.width, target.height);
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          finish(null);
          return;
        }

        ctx.clearRect(0, 0, target.width, target.height);
        ctx.drawImage(img, 0, 0, target.width, target.height);
        const imageData = ctx.getImageData(0, 0, target.width, target.height);
        finish(imageData.data);
      } catch {
        // Canvas may be tainted by cross-origin headers or image decode may fail
        finish(null);
      }
    };

    img.onerror = () => {
      finish(null);
    };

    img.src = coverUrl;
  });
}

function attachCallerSignal(
  coverUrl: string,
  entry: InFlightEntry,
  signal?: AbortSignal
): Promise<string[] | null> {
  if (!signal) {
    return entry.promise.finally(() => {
      entry.refCount = Math.max(0, entry.refCount - 1);
    });
  }

  return new Promise<string[] | null>((resolve) => {
    let settled = false;

    const onAbort = () => {
      if (settled) return;
      settled = true;
      entry.refCount = Math.max(0, entry.refCount - 1);
      if (entry.refCount === 0) {
        entry.controller.abort();
        if (inFlightRequests.get(coverUrl) === entry) {
          inFlightRequests.delete(coverUrl);
        }
      }
      resolve(null);
    };

    if (signal.aborted) {
      onAbort();
      return;
    }

    signal.addEventListener("abort", onAbort, { once: true });

    entry.promise.then(
      (result) => {
        if (settled) return;
        settled = true;
        signal.removeEventListener("abort", onAbort);
        entry.refCount = Math.max(0, entry.refCount - 1);
        resolve(result);
      },
      () => {
        if (settled) return;
        settled = true;
        signal.removeEventListener("abort", onAbort);
        entry.refCount = Math.max(0, entry.refCount - 1);
        resolve(null);
      }
    );
  });
}

/**
 * Extracts and caches up to 3 ranked chromatic colors for an album cover URL.
 *
 * Supports cancellation via `options.signal`: when all waiters for a URL abort
 * before extraction finishes, the image load is aborted, QuantizerCelebi is
 * skipped, and the cache is NOT poisoned with `null`.
 *
 * Returns `null` when the URL is missing, procedural SVG, unreadable,
 * achromatic, or aborted — signalling the caller to keep the fallback color.
 */
export async function extractPaletteFromCoverUrl(
  coverUrl: string | null | undefined,
  loader: ImageBytesLoader = loadImageBytesViaCanvas,
  options?: CoverAccentLoadOptions
): Promise<string[] | null> {
  if (!isRealAlbumCoverUrl(coverUrl) || options?.signal?.aborted) {
    return null;
  }

  const cached = readCachedPalette(coverUrl);
  if (cached !== undefined) {
    return cached;
  }

  let entry = inFlightRequests.get(coverUrl);
  if (entry) {
    entry.refCount += 1;
    return attachCallerSignal(coverUrl, entry, options?.signal);
  }

  const controller = new AbortController();
  const createdEntry: InFlightEntry = {
    promise: Promise.resolve(null),
    controller,
    refCount: 1,
  };

  createdEntry.promise = (async () => {
    try {
      const bytes = await loader(coverUrl, {
        signal: controller.signal,
        timeoutMs: options?.timeoutMs,
      });
      if (controller.signal.aborted) {
        return null;
      }
      const colors = bytes ? extractPaletteFromImageBytes(bytes, 3) : [];
      if (controller.signal.aborted) {
        return null;
      }
      const result = colors.length > 0 ? colors : null;
      writeCachedPalette(coverUrl, result);
      return result;
    } catch {
      if (!controller.signal.aborted) {
        writeCachedPalette(coverUrl, null);
      }
      return null;
    } finally {
      if (inFlightRequests.get(coverUrl) === createdEntry) {
        inFlightRequests.delete(coverUrl);
      }
    }
  })();

  inFlightRequests.set(coverUrl, createdEntry);
  return attachCallerSignal(coverUrl, createdEntry, options?.signal);
}

/**
 * Extracts and caches the Material 3 accent color for an album cover URL.
 *
 * Returns `null` when the URL is missing, procedural SVG, unreadable, or
 * achromatic — signalling the caller to keep the generated fallback color.
 */
export async function extractAccentFromCoverUrl(
  coverUrl: string | null | undefined,
  loader: ImageBytesLoader = loadImageBytesViaCanvas,
  options?: CoverAccentLoadOptions
): Promise<string | null> {
  const palette = await extractPaletteFromCoverUrl(coverUrl, loader, options);
  return palette?.[0] ?? null;
}

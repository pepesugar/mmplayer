import {
  QuantizerCelebi,
  Score,
  argbFromRgb,
  hexFromArgb,
} from "@material/material-color-utilities";

export const MAX_SAMPLE_DIMENSION = 32;
export const DEFAULT_ACCENT_CACHE_LIMIT = 256;
export const DEFAULT_IMAGE_LOAD_TIMEOUT_MS = 4000;
const QUANTIZER_MAX_COLORS = 128;
const NO_COLOR_SENTINEL = 0;

export interface CoverAccentLoadOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
}

interface InFlightEntry {
  promise: Promise<string | null>;
  controller: AbortController;
  refCount: number;
}

/**
 * Bounded LRU in-memory cache of resolved cover accent hex values by cover URL.
 * `null` means extraction produced no usable chromatic color or failed,
 * so the caller should keep the album's generated fallback color.
 */
const accentCache = new Map<string, string | null>();
const inFlightRequests = new Map<string, InFlightEntry>();
let accentCacheLimit = DEFAULT_ACCENT_CACHE_LIMIT;
let sharedSampleCanvas: HTMLCanvasElement | null = null;

function readCachedAccent(coverUrl: string): string | null | undefined {
  if (!accentCache.has(coverUrl)) return undefined;
  const value = accentCache.get(coverUrl) ?? null;
  // Refresh LRU recency
  accentCache.delete(coverUrl);
  accentCache.set(coverUrl, value);
  return value;
}

function writeCachedAccent(coverUrl: string, value: string | null): void {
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
 * Extracts the best Material Design 3 seed hex color from raw RGBA pixel bytes
 * using Google's QuantizerCelebi + Score pipeline.
 *
 * Returns `null` if there are no opaque pixels or if the image is purely
 * achromatic (grayscale/black/white) and yields no suitable theme accent.
 */
export function extractAccentFromImageBytes(
  imageBytes: Uint8ClampedArray | Uint8Array | readonly number[]
): string | null {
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
    return null;
  }

  const quantized = QuantizerCelebi.quantize(pixels, QUANTIZER_MAX_COLORS);
  if (quantized.size === 0) {
    return null;
  }

  const ranked = Score.score(quantized, {
    desired: 1,
    fallbackColorARGB: NO_COLOR_SENTINEL,
    filter: true,
  });

  const top = ranked[0];
  if (top === undefined || top === NO_COLOR_SENTINEL) {
    return null;
  }

  return hexFromArgb(top);
}

/**
 * Synchronous lookup in the accent cache.
 * Returns `undefined` on cache miss, `null` if extraction previously failed or
 * found no chromatic color, or the cached `#rrggbb` hex string.
 */
export function getCachedCoverAccent(
  coverUrl: string | null | undefined
): string | null | undefined {
  if (!isRealAlbumCoverUrl(coverUrl)) return undefined;
  return readCachedAccent(coverUrl);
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

/** Clears the in-memory cover accent cache (primarily for tests). */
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
): Promise<string | null> {
  if (!signal) {
    return entry.promise.finally(() => {
      entry.refCount = Math.max(0, entry.refCount - 1);
    });
  }

  return new Promise<string | null>((resolve) => {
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
 * Extracts and caches the Material 3 accent color for an album cover URL.
 *
 * Supports cancellation via `options.signal`: when all waiters for a URL abort
 * before extraction finishes, the image load is aborted, QuantizerCelebi is
 * skipped, and the cache is NOT poisoned with `null`.
 *
 * Returns `null` when the URL is missing, procedural SVG, unreadable,
 * achromatic, or aborted — signalling the caller to keep the fallback color.
 */
export async function extractAccentFromCoverUrl(
  coverUrl: string | null | undefined,
  loader: ImageBytesLoader = loadImageBytesViaCanvas,
  options?: CoverAccentLoadOptions
): Promise<string | null> {
  if (!isRealAlbumCoverUrl(coverUrl) || options?.signal?.aborted) {
    return null;
  }

  const cached = readCachedAccent(coverUrl);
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
      const accent = bytes ? extractAccentFromImageBytes(bytes) : null;
      if (controller.signal.aborted) {
        return null;
      }
      writeCachedAccent(coverUrl, accent);
      return accent;
    } catch {
      if (!controller.signal.aborted) {
        writeCachedAccent(coverUrl, null);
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

import {
  QuantizerCelebi,
  Score,
  argbFromRgb,
  hexFromArgb,
} from "@material/material-color-utilities";

const MAX_SAMPLE_DIMENSION = 64;
const QUANTIZER_MAX_COLORS = 128;
const NO_COLOR_SENTINEL = 0;

/**
 * In-memory cache of resolved cover accent hex values by cover URL.
 * `null` means extraction produced no usable chromatic color or failed,
 * so the caller should keep the album's generated fallback color.
 */
const accentCache = new Map<string, string | null>();
const inFlightRequests = new Map<string, Promise<string | null>>();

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
  return accentCache.get(coverUrl);
}

/** Clears the in-memory cover accent cache (primarily for tests). */
export function clearCoverAccentCache(): void {
  accentCache.clear();
  inFlightRequests.clear();
}

export type ImageBytesLoader = (
  coverUrl: string
) => Promise<Uint8ClampedArray | null>;

function loadImageBytesViaCanvas(
  coverUrl: string
): Promise<Uint8ClampedArray | null> {
  if (typeof document === "undefined" || typeof Image === "undefined") {
    return Promise.resolve(null);
  }

  return new Promise<Uint8ClampedArray | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";

    const cleanup = () => {
      img.onload = null;
      img.onerror = null;
    };

    img.onload = () => {
      cleanup();
      try {
        const naturalWidth = img.naturalWidth || img.width;
        const naturalHeight = img.naturalHeight || img.height;
        const target = computeSampleSize(naturalWidth, naturalHeight);
        if (target.width === 0 || target.height === 0) {
          resolve(null);
          return;
        }

        const canvas = document.createElement("canvas");
        canvas.width = target.width;
        canvas.height = target.height;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          resolve(null);
          return;
        }

        ctx.drawImage(img, 0, 0, target.width, target.height);
        const imageData = ctx.getImageData(0, 0, target.width, target.height);
        resolve(imageData.data);
      } catch {
        // Canvas may be tainted by cross-origin headers or image decode may fail
        resolve(null);
      }
    };

    img.onerror = () => {
      cleanup();
      resolve(null);
    };

    img.src = coverUrl;
  });
}

/**
 * Extracts and caches the Material 3 accent color for an album cover URL.
 *
 * Returns `null` when the URL is missing, procedural SVG, unreadable, or
 * achromatic — signalling the caller to keep the generated fallback color.
 */
export async function extractAccentFromCoverUrl(
  coverUrl: string | null | undefined,
  loader: ImageBytesLoader = loadImageBytesViaCanvas
): Promise<string | null> {
  if (!isRealAlbumCoverUrl(coverUrl)) {
    return null;
  }

  if (accentCache.has(coverUrl)) {
    return accentCache.get(coverUrl) ?? null;
  }

  const existing = inFlightRequests.get(coverUrl);
  if (existing) {
    return existing;
  }

  const pending = (async () => {
    try {
      const bytes = await loader(coverUrl);
      const accent = bytes ? extractAccentFromImageBytes(bytes) : null;
      accentCache.set(coverUrl, accent);
      return accent;
    } catch {
      accentCache.set(coverUrl, null);
      return null;
    } finally {
      inFlightRequests.delete(coverUrl);
    }
  })();

  inFlightRequests.set(coverUrl, pending);
  return pending;
}

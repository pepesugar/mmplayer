import {
  Hct,
  QuantizerCelebi,
  Score,
  argbFromHex,
  argbFromRgb,
  hexFromArgb,
} from "@material/material-color-utilities";
import type { AmbientPalette } from "$lib/types";

const MAX_SAMPLE_DIMENSION = 64;
const QUANTIZER_MAX_COLORS = 128;
const NO_COLOR_SENTINEL = 0;
const DEFAULT_AMBIENT_FALLBACK = "#8C7AE6";

/**
 * In-memory cache of resolved cover palettes (1..3 ranked hex colors) by cover URL.
 * `null` means extraction produced no usable chromatic color or failed,
 * so the caller should keep the album's generated fallback color.
 */
const paletteCache = new Map<string, string[] | null>();
const inFlightRequests = new Map<string, Promise<string[] | null>>();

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
  return paletteCache.get(coverUrl);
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

/** Clears the in-memory cover accent/palette cache (primarily for tests). */
export function clearCoverAccentCache(): void {
  paletteCache.clear();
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
 * Extracts and caches up to 3 ranked chromatic colors for an album cover URL.
 */
export async function extractPaletteFromCoverUrl(
  coverUrl: string | null | undefined,
  loader: ImageBytesLoader = loadImageBytesViaCanvas
): Promise<string[] | null> {
  if (!isRealAlbumCoverUrl(coverUrl)) {
    return null;
  }

  if (paletteCache.has(coverUrl)) {
    return paletteCache.get(coverUrl) ?? null;
  }

  const existing = inFlightRequests.get(coverUrl);
  if (existing) {
    return existing;
  }

  const pending = (async () => {
    try {
      const bytes = await loader(coverUrl);
      const colors = bytes ? extractPaletteFromImageBytes(bytes, 3) : [];
      const result = colors.length > 0 ? colors : null;
      paletteCache.set(coverUrl, result);
      return result;
    } catch {
      paletteCache.set(coverUrl, null);
      return null;
    } finally {
      inFlightRequests.delete(coverUrl);
    }
  })();

  inFlightRequests.set(coverUrl, pending);
  return pending;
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
  const palette = await extractPaletteFromCoverUrl(coverUrl, loader);
  return palette?.[0] ?? null;
}

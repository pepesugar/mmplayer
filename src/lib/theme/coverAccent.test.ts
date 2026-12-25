import { Hct, argbFromHex } from "@material/material-color-utilities";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  clearCoverAccentCache,
  computeSampleSize,
  extractAccentFromCoverUrl,
  extractAccentFromImageBytes,
  extractPaletteFromCoverUrl,
  extractPaletteFromImageBytes,
  getCachedCoverAccent,
  getCachedCoverPalette,
  harmonizeAmbientPalette,
  isRealAlbumCoverUrl,
} from "./coverAccent";

function makeSolidRgba(
  r: number,
  g: number,
  b: number,
  a = 255,
  pixelCount = 64
): Uint8ClampedArray {
  const data = new Uint8ClampedArray(pixelCount * 4);
  for (let i = 0; i < pixelCount; i += 1) {
    const offset = i * 4;
    data[offset] = r;
    data[offset + 1] = g;
    data[offset + 2] = b;
    data[offset + 3] = a;
  }
  return data;
}

afterEach(() => {
  clearCoverAccentCache();
});

describe("isRealAlbumCoverUrl", () => {
  it("returns false for missing, empty, and procedural SVG URLs", () => {
    expect(isRealAlbumCoverUrl(null)).toBe(false);
    expect(isRealAlbumCoverUrl(undefined)).toBe(false);
    expect(isRealAlbumCoverUrl("")).toBe(false);
    expect(isRealAlbumCoverUrl("   ")).toBe(false);
    expect(
      isRealAlbumCoverUrl("data:image/svg+xml;utf8,%3Csvg%3E%3C/svg%3E")
    ).toBe(false);
    expect(
      isRealAlbumCoverUrl("DATA:IMAGE/SVG+XML;base64,PHN2Zz48L3N2Zz4=")
    ).toBe(false);
  });

  it("returns true for asset protocol, http(s), blob, and raster data URLs", () => {
    expect(
      isRealAlbumCoverUrl("http://asset.localhost/C%3A%2Fcovers%2Fabc.jpg")
    ).toBe(true);
    expect(
      isRealAlbumCoverUrl("https://asset.localhost/C%3A%2Fcovers%2Fabc.png")
    ).toBe(true);
    expect(isRealAlbumCoverUrl("asset://localhost/covers/abc.jpg")).toBe(true);
    expect(isRealAlbumCoverUrl("blob:http://localhost:1420/1234")).toBe(true);
    expect(isRealAlbumCoverUrl("data:image/jpeg;base64,/9j/4AAQ")).toBe(true);
    expect(isRealAlbumCoverUrl("data:image/png;base64,iVBORw0KGgo=")).toBe(true);
  });
});

describe("computeSampleSize", () => {
  it("downscales large images preserving aspect ratio", () => {
    expect(computeSampleSize(3000, 3000, 64)).toEqual({ width: 64, height: 64 });
    expect(computeSampleSize(1280, 640, 64)).toEqual({ width: 64, height: 32 });
    expect(computeSampleSize(640, 1280, 64)).toEqual({ width: 32, height: 64 });
  });

  it("keeps small images at their original dimensions", () => {
    expect(computeSampleSize(32, 48, 64)).toEqual({ width: 32, height: 48 });
  });

  it("returns zero dimensions for non-positive inputs", () => {
    expect(computeSampleSize(0, 100, 64)).toEqual({ width: 0, height: 0 });
    expect(computeSampleSize(-10, 50, 64)).toEqual({ width: 0, height: 0 });
  });
});

describe("extractAccentFromImageBytes", () => {
  it("extracts a chromatic accent hex matching the dominant cover hue", () => {
    const redHex = extractAccentFromImageBytes(makeSolidRgba(220, 45, 45));
    const blueHex = extractAccentFromImageBytes(makeSolidRgba(40, 110, 230));

    expect(redHex).toMatch(/^#[0-9a-f]{6}$/i);
    expect(blueHex).toMatch(/^#[0-9a-f]{6}$/i);
    expect(redHex).not.toBe(blueHex);

    const redHue = Hct.fromInt(argbFromHex(redHex!)).hue;
    const blueHue = Hct.fromInt(argbFromHex(blueHex!)).hue;
    expect(redHue).toBeLessThan(60);
    expect(blueHue).toBeGreaterThan(200);
    expect(blueHue).toBeLessThan(290);
  });

  it("returns null for empty or fully transparent pixel buffers", () => {
    expect(extractAccentFromImageBytes(new Uint8ClampedArray(0))).toBeNull();
    expect(
      extractAccentFromImageBytes(makeSolidRgba(220, 45, 45, 0))
    ).toBeNull();
  });

  it("returns null for purely grayscale/monochrome images", () => {
    expect(extractAccentFromImageBytes(makeSolidRgba(0, 0, 0))).toBeNull();
    expect(extractAccentFromImageBytes(makeSolidRgba(128, 128, 128))).toBeNull();
    expect(extractAccentFromImageBytes(makeSolidRgba(255, 255, 255))).toBeNull();
  });
});

describe("extractAccentFromCoverUrl", () => {
  it("skips loader and returns null for procedural SVG or missing URLs", async () => {
    const loader = vi.fn(async () => makeSolidRgba(220, 45, 45));

    expect(await extractAccentFromCoverUrl(null, loader)).toBeNull();
    expect(
      await extractAccentFromCoverUrl("data:image/svg+xml;utf8,<svg/>", loader)
    ).toBeNull();
    expect(loader).not.toHaveBeenCalled();
  });

  it("caches extracted accent by cover URL and deduplicates concurrent requests", async () => {
    const url = "http://asset.localhost/covers/album-1.jpg";
    const loader = vi.fn(async () => makeSolidRgba(35, 165, 95));

    const [first, second] = await Promise.all([
      extractAccentFromCoverUrl(url, loader),
      extractAccentFromCoverUrl(url, loader),
    ]);

    expect(loader).toHaveBeenCalledTimes(1);
    expect(first).toMatch(/^#[0-9a-f]{6}$/i);
    expect(second).toBe(first);
    expect(getCachedCoverAccent(url)).toBe(first);

    const third = await extractAccentFromCoverUrl(url, loader);
    expect(third).toBe(first);
    expect(loader).toHaveBeenCalledTimes(1);
  });

  it("caches null when image loading fails or throws", async () => {
    const url = "http://asset.localhost/covers/broken.jpg";
    const loader = vi.fn(async () => {
      throw new Error("decode failed");
    });

    expect(await extractAccentFromCoverUrl(url, loader)).toBeNull();
    expect(getCachedCoverAccent(url)).toBeNull();
    expect(await extractAccentFromCoverUrl(url, loader)).toBeNull();
    expect(loader).toHaveBeenCalledTimes(1);
  });
});

describe("extractPaletteFromImageBytes & harmonizeAmbientPalette", () => {
  it("extracts multiple distinct ranked colors from a multi-color cover", () => {
    const red = makeSolidRgba(220, 45, 55, 255, 48);
    const blue = makeSolidRgba(35, 110, 235, 255, 48);
    const emerald = makeSolidRgba(30, 185, 115, 255, 48);
    const combined = new Uint8ClampedArray(red.length + blue.length + emerald.length);
    combined.set(red, 0);
    combined.set(blue, red.length);
    combined.set(emerald, red.length + blue.length);

    const palette = extractPaletteFromImageBytes(combined, 3);
    expect(palette.length).toBeGreaterThanOrEqual(2);
    expect(palette.length).toBeLessThanOrEqual(3);
    for (const hex of palette) {
      expect(hex).toMatch(/^#[0-9a-f]{6}$/i);
    }
    expect(new Set(palette).size).toBe(palette.length);
  });

  it("harmonizes 0, 1, 2, or 3 extracted colors into a 3-color ambient tuple", () => {
    for (const input of [
      [],
      ["#D85C5C"],
      ["#D85C5C", "#3A7BD5"],
      ["#D85C5C", "#3A7BD5", "#2E9E6B"],
    ]) {
      const tuple = harmonizeAmbientPalette(input, "#8C7AE6");
      expect(tuple).toHaveLength(3);
      for (const hex of tuple) {
        expect(hex).toMatch(/^#[0-9a-f]{6}$/i);
      }
      // All 3 ambient layers should be distinct so gradients actually blend
      expect(new Set(tuple).size).toBe(3);
    }
  });

  it("shares cache between extractPaletteFromCoverUrl and getCachedCoverAccent", async () => {
    const url = "http://asset.localhost/covers/multi.jpg";
    const loader = vi.fn(async () => makeSolidRgba(185, 65, 210));

    const palette = await extractPaletteFromCoverUrl(url, loader);
    expect(palette).not.toBeNull();
    expect(getCachedCoverPalette(url)).toEqual(palette);
    expect(getCachedCoverAccent(url)).toBe(palette![0]);
    expect(await extractAccentFromCoverUrl(url, loader)).toBe(palette![0]);
    expect(loader).toHaveBeenCalledTimes(1);
  });
});

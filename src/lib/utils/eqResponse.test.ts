import { describe, expect, it } from "vitest";
import {
  EQ_RESPONSE_SAMPLE_RATE,
  bandMagnitudeDb,
  cascadeMagnitudeDb,
} from "./eqResponse";
import type { ParamBand } from "$lib/types";

const band = (patch: Partial<ParamBand>): ParamBand => ({
  bandType: "peaking",
  freqHz: 1000,
  gainDb: 6,
  q: 1,
  ...patch,
});

describe("bandMagnitudeDb", () => {
  it("peaking boost at center frequency matches target gain", () => {
    const db = bandMagnitudeDb(band({ freqHz: 1000, gainDb: 6, q: 1 }), 1000);
    expect(db).toBeCloseTo(6, 1);
  });

  it("peaking is neutral far from center", () => {
    const low = bandMagnitudeDb(band({ freqHz: 1000, gainDb: 9 }), 20);
    const high = bandMagnitudeDb(band({ freqHz: 1000, gainDb: 9 }), 20000);
    expect(Math.abs(low)).toBeLessThan(0.5);
    expect(Math.abs(high)).toBeLessThan(0.5);
  });

  it("peaking with zero gain is unity everywhere", () => {
    const b = band({ gainDb: 0 });
    expect(bandMagnitudeDb(b, 100)).toBeCloseTo(0, 6);
    expect(bandMagnitudeDb(b, 1000)).toBeCloseTo(0, 6);
    expect(bandMagnitudeDb(b, 10000)).toBeCloseTo(0, 6);
  });

  it("lowShelf boosts lows and stays neutral at highs", () => {
    const b = band({ bandType: "lowShelf", freqHz: 200, gainDb: 6 });
    expect(bandMagnitudeDb(b, 20)).toBeCloseTo(6, 1);
    expect(bandMagnitudeDb(b, 2000)).toBeCloseTo(0, 1);
  });

  it("highShelf boosts highs and stays neutral at lows", () => {
    const b = band({ bandType: "highShelf", freqHz: 5000, gainDb: -6 });
    expect(bandMagnitudeDb(b, 20000)).toBeCloseTo(-6, 1);
    expect(bandMagnitudeDb(b, 500)).toBeCloseTo(0, 1);
  });

  it("lowCut attenuates below cutoff and passes above", () => {
    const b = band({ bandType: "lowCut", freqHz: 200, q: 0.7, gainDb: 0 });
    expect(bandMagnitudeDb(b, 20)).toBeLessThan(-12);
    expect(bandMagnitudeDb(b, 2000)).toBeGreaterThan(-0.5);
  });

  it("highCut attenuates above cutoff and passes below", () => {
    const b = band({ bandType: "highCut", freqHz: 5000, q: 0.7, gainDb: 0 });
    expect(bandMagnitudeDb(b, 20000)).toBeLessThan(-12);
    expect(bandMagnitudeDb(b, 500)).toBeGreaterThan(-0.5);
  });

  it("degenerate inputs fall back to identity", () => {
    expect(bandMagnitudeDb(band({ freqHz: 0 }), 100)).toBeCloseTo(0, 6);
    expect(bandMagnitudeDb(band({ q: 0 }), 100)).toBeCloseTo(0, 6);
    expect(
      bandMagnitudeDb(band({ freqHz: EQ_RESPONSE_SAMPLE_RATE / 2 }), 100)
    ).toBeCloseTo(0, 6);
  });
});

describe("cascadeMagnitudeDb", () => {
  it("empty or undefined bands are zero", () => {
    expect(cascadeMagnitudeDb([], 1000)).toBe(0);
    expect(cascadeMagnitudeDb(undefined, 1000)).toBe(0);
  });

  it("sums band responses (cascade of filters multiplies magnitudes)", () => {
    const bands = [
      band({ freqHz: 1000, gainDb: 6 }),
      band({ freqHz: 1000, gainDb: 6 }),
    ];
    expect(cascadeMagnitudeDb(bands, 1000)).toBeCloseTo(12, 1);
  });

  it("sums mixed band types at a probing frequency", () => {
    const bands = [
      band({ bandType: "lowShelf", freqHz: 200, gainDb: 6 }),
      band({ bandType: "highShelf", freqHz: 5000, gainDb: 6 }),
    ];
    // На 20 Гц работает только низкая полка, на 20 кГц — только высокая.
    expect(cascadeMagnitudeDb(bands, 20)).toBeCloseTo(6, 1);
    expect(cascadeMagnitudeDb(bands, 20000)).toBeCloseTo(6, 1);
  });
});

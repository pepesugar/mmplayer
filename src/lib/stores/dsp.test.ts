import { describe, expect, it } from "vitest";
import { DspStore, formatBandDb } from "./dsp.svelte";

describe("DspStore", () => {
  it("starts in Bypass mode with 10 flat bands", () => {
    const store = new DspStore();
    expect(store.bypass).toBe(true);
    expect(store.bands).toHaveLength(10);
    expect(store.bands.every((b) => b === 0)).toBe(true);
    expect(store.preampDb).toBe(0);
  });

  it("disables bypass automatically when adjusting EQ or preamp and clamps values", () => {
    const store = new DspStore();
    store.setBand(0, 20);
    expect(store.bands[0]).toBe(12);
    expect(store.bypass).toBe(false);

    store.setPreamp(-18);
    expect(store.preampDb).toBe(-12);

    store.stepPreamp(0.5);
    expect(store.preampDb).toBe(-11.5);
    store.stepPreamp(-2);
    expect(store.preampDb).toBe(-12);

    store.setCrossfade(15);
    expect(store.crossfadeSec).toBe(12);

    store.resetBand(0);
    expect(store.bands[0]).toBe(0);

    store.reset();
    expect(store.preampDb).toBe(0);
    expect(store.bands.every((b) => b === 0)).toBe(true);
  });

  it("hydrates persisted DSP state with clamping and 10-band normalization", () => {
    const store = new DspStore();
    store.hydrate({
      bypass: false,
      crossfadeSec: 4.5,
      preampDb: -15,
      bands: [2.5, 18, Number.NaN, -3.5],
    });
    expect(store.bypass).toBe(false);
    expect(store.crossfadeSec).toBe(4.5);
    expect(store.preampDb).toBe(-12);
    expect(store.bands).toEqual([2.5, 12, 0, -3.5, 0, 0, 0, 0, 0, 0]);
  });

  it("formats band dB values cleanly with half-step precision", () => {
    expect(formatBandDb(0)).toBe("0");
    expect(formatBandDb(-0)).toBe("0");
    expect(formatBandDb(3)).toBe("+3");
    expect(formatBandDb(-4)).toBe("-4");
    expect(formatBandDb(1.5)).toBe("+1.5");
    expect(formatBandDb(-0.5)).toBe("-0.5");
    expect(formatBandDb(Number.NaN)).toBe("0");
  });

  it("accepts manual pre-gain mode but only auto-enables DSP for ReplayGain modes", () => {
    const store = new DspStore();
    store.setReplayGainMode("manual");
    expect(store.replayGainMode).toBe("manual");
    expect(store.bypass).toBe(true);

    store.setReplayGainMode("track");
    expect(store.replayGainMode).toBe("track");
    expect(store.bypass).toBe(false);

    store.setBypass(true);
    store.setReplayGainMode("album");
    expect(store.bypass).toBe(false);

    store.setReplayGainMode("off");
    expect(store.replayGainMode).toBe("off");
  });

  it("hydrates manual replay gain mode and falls back for unknown values", () => {
    const store = new DspStore();
    store.hydrate({
      bypass: false,
      crossfadeSec: 2,
      preampDb: 0,
      bands: [],
      replayGainMode: "manual",
    });
    expect(store.replayGainMode).toBe("manual");
    store.hydrate({
      bypass: false,
      crossfadeSec: 2,
      preampDb: 0,
      bands: [],
      replayGainMode: "bogus" as unknown as "manual",
    });
    expect(store.replayGainMode).toBe("off");
  });
});

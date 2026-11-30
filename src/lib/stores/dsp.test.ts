import { describe, expect, it } from "vitest";
import { DspStore } from "./dsp.svelte";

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

    store.setCrossfade(15);
    expect(store.crossfadeSec).toBe(12);

    store.reset();
    expect(store.preampDb).toBe(0);
    expect(store.bands.every((b) => b === 0)).toBe(true);
  });

  it("applies imported DSP state with clamping", () => {
    const store = new DspStore();
    store.applyState({
      bypass: false,
      crossfadeSec: 5.25,
      preampDb: 15,
      bands: [-15, 2, 0, 0, 0, 0, 0, 0, 0, 14],
    });
    expect(store.bypass).toBe(false);
    expect(store.crossfadeSec).toBe(5.3);
    expect(store.preampDb).toBe(12);
    expect(store.bands[0]).toBe(-12);
    expect(store.bands[1]).toBe(2);
    expect(store.bands[9]).toBe(12);
  });
});

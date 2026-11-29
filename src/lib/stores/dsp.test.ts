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
});

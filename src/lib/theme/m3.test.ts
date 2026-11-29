import { describe, expect, it } from "vitest";
import { DEFAULT_SEED_HEX, generateM3Tokens } from "./m3";

describe("generateM3Tokens", () => {
  it("generates distinct dark and light M3 tonal palettes", () => {
    const dark = generateM3Tokens("#D85C5C", true);
    const light = generateM3Tokens("#D85C5C", false);

    expect(dark.primary).toMatch(/^#[0-9a-f]{6}$/i);
    expect(light.primary).toMatch(/^#[0-9a-f]{6}$/i);
    expect(dark.surface).not.toBe(light.surface);
    expect(dark.surfaceContainerLow).not.toBe(dark.surfaceContainerHighest);
  });

  it("falls back to default seed on invalid hex", () => {
    const fallback = generateM3Tokens("not-a-color", true);
    const expected = generateM3Tokens(DEFAULT_SEED_HEX, true);
    expect(fallback.primary).toBe(expected.primary);
  });

  it("tints surfaces in full mode while keeping neutral surfaces in accent mode", () => {
    const redAccent = generateM3Tokens("#D85C5C", true, "accent");
    const blueAccent = generateM3Tokens("#4A8FD6", true, "accent");
    expect(redAccent.surface).toBe(blueAccent.surface);
    expect(redAccent.primary).not.toBe(blueAccent.primary);

    const redFull = generateM3Tokens("#D85C5C", true, "full");
    const blueFull = generateM3Tokens("#4A8FD6", true, "full");
    expect(redFull.surface).not.toBe(blueFull.surface);
    expect(redFull.surfaceContainer).not.toBe(blueFull.surfaceContainer);
  });
});

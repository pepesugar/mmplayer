import { describe, expect, it } from "vitest";
import {
  DEFAULT_SEED_HEX,
  OLED_ACCENT_HEX,
  applyM3Tokens,
  generateM3Tokens,
} from "./m3";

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

  it("generates true-black OLED palette with fixed pure-white accent regardless of seed or scope", () => {
    const oledFromRedAccent = generateM3Tokens("#D85C5C", "oled", "accent");
    const oledFromGreenFull = generateM3Tokens("#2E9E6B", "oled", "full");
    const oledDefault = generateM3Tokens(OLED_ACCENT_HEX, "oled", "accent");

    expect(oledDefault.background).toBe("#000000");
    expect(oledDefault.surface).toBe("#000000");
    expect(oledDefault.surfaceContainerLowest).toBe("#000000");
    expect(oledDefault.primary).toBe("#FFFFFF");
    expect(oledDefault.onPrimary).toBe("#000000");
    expect(oledDefault.surfaceContainer).not.toBe("#000000");
    expect(oledDefault.surfaceContainerHigh).not.toBe(
      oledDefault.surfaceContainer
    );

    // Fixed accent & surfaces regardless of album seed or dynamic color scope
    expect(oledFromRedAccent).toEqual(oledDefault);
    expect(oledFromGreenFull).toEqual(oledDefault);

    // Distinct from regular dark theme
    const dark = generateM3Tokens(DEFAULT_SEED_HEX, "dark", "accent");
    expect(oledDefault.background).not.toBe(dark.background);
    expect(oledDefault.primary).not.toBe(dark.primary);
  });
});

describe("applyM3Tokens", () => {
  it("sets data-theme='oled' and colorScheme='dark' for OLED theme", () => {
    const props = new Map<string, string>();
    const fakeRoot = {
      dataset: {} as Record<string, string>,
      style: {
        colorScheme: "",
        setProperty(name: string, value: string) {
          props.set(name, value);
        },
      },
    } as unknown as HTMLElement;

    const tokens = generateM3Tokens("#FF0000", "oled");
    applyM3Tokens(tokens, "oled", fakeRoot);

    expect(fakeRoot.dataset.theme).toBe("oled");
    expect(fakeRoot.style.colorScheme).toBe("dark");
    expect(props.get("--md-sys-color-background")).toBe("#000000");
    expect(props.get("--md-sys-color-surface")).toBe("#000000");
    expect(props.get("--md-sys-color-primary")).toBe(tokens.primary);
  });

  it("sets data-theme='light' and colorScheme='light' for light theme", () => {
    const fakeRoot = {
      dataset: {} as Record<string, string>,
      style: {
        colorScheme: "",
        setProperty() {},
      },
    } as unknown as HTMLElement;

    const tokens = generateM3Tokens(DEFAULT_SEED_HEX, "light");
    applyM3Tokens(tokens, "light", fakeRoot);

    expect(fakeRoot.dataset.theme).toBe("light");
    expect(fakeRoot.style.colorScheme).toBe("light");
  });
});

import { describe, expect, it } from "vitest";
import {
  DARK_SUBMENU_OPTIONS,
  OLED_DYNAMIC_COLOR_LOCKED_MESSAGE,
  getDarkSegmentLabel,
  getDynamicColorDescription,
  getThemeModeDescription,
  isDarkFamilyMode,
} from "./themeSettings";

describe("themeSettings helpers", () => {
  it("recognizes dark and oled as members of the dark segment family", () => {
    expect(isDarkFamilyMode("dark")).toBe(true);
    expect(isDarkFamilyMode("oled")).toBe(true);
    expect(isDarkFamilyMode("light")).toBe(false);
    expect(isDarkFamilyMode("system")).toBe(false);
  });

  it("shows OLED label on the dark segment only when OLED mode is active", () => {
    expect(getDarkSegmentLabel("oled")).toBe("OLED");
    expect(getDarkSegmentLabel("dark")).toBe("темный");
    expect(getDarkSegmentLabel("light")).toBe("темный");
    expect(getDarkSegmentLabel("system")).toBe("темный");
  });

  it("exposes dark and oled submenu options in order", () => {
    expect(DARK_SUBMENU_OPTIONS.map((o) => o.value)).toEqual(["dark", "oled"]);
    expect(OLED_DYNAMIC_COLOR_LOCKED_MESSAGE).toContain("OLED");
  });

  it("returns dedicated OLED descriptions for theme and dynamic color blocks", () => {
    expect(getThemeModeDescription("oled")).toContain("OLED");
    expect(getThemeModeDescription("dark")).not.toBe(
      getThemeModeDescription("oled")
    );

    const lockedDesc = getDynamicColorDescription("full", true);
    expect(lockedDesc).toContain("OLED");
    expect(getDynamicColorDescription("accent", true)).toBe(lockedDesc);
    expect(getDynamicColorDescription("full", false)).toContain("Material You");
    expect(getDynamicColorDescription("accent", false)).toContain("акцентные");
  });
});

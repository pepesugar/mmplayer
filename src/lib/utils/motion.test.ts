import { describe, expect, it } from "vitest";
import {
  computeClipInsets,
  computeHeroDelta,
  computeScaledBorderRadius,
  formatClipPathInset,
  interpolatePlayPausePaths,
  m3CoverSlide,
  m3EmphasizedEase,
  m3Modal,
  m3Popover,
  m3Toast,
} from "./motion";

describe("motion utilities", () => {
  it("computes FLIP delta for valid source and target rects", () => {
    const delta = computeHeroDelta(
      { left: 20, top: 600, width: 48, height: 48 },
      { left: 120, top: 100, width: 384, height: 384 }
    );

    expect(delta.isValid).toBe(true);
    expect(delta.dx).toBe(-100);
    expect(delta.dy).toBe(500);
    expect(delta.sx).toBeCloseTo(0.125);
    expect(delta.sy).toBeCloseTo(0.125);
  });

  it("marks FLIP delta invalid when any dimension is zero or negative", () => {
    expect(
      computeHeroDelta(
        { left: 0, top: 0, width: 0, height: 48 },
        { left: 10, top: 10, width: 200, height: 200 }
      ).isValid
    ).toBe(false);

    expect(
      computeHeroDelta(
        { left: 0, top: 0, width: 48, height: 48 },
        { left: 10, top: 10, width: 200, height: 0 }
      ).isValid
    ).toBe(false);
  });

  it("compensates border-radius for initial FLIP scale and preserves circles", () => {
    expect(computeScaledBorderRadius("12px", 0.5)).toBe("24.00px");
    expect(computeScaledBorderRadius("9999px", 0.25)).toBe("9999px");
    expect(computeScaledBorderRadius("50%", 0.25)).toBe("9999px");
  });

  it("computes scroll container clip insets and scales clip-path to local coordinates", () => {
    const insets = computeClipInsets(
      { left: 100, top: 720, width: 160, height: 160 },
      { left: 0, top: 60, width: 1200, height: 740 }
    );
    expect(insets).toEqual({ top: 0, right: 0, bottom: 80, left: 0 });
    expect(formatClipPathInset(insets, "24px", 0.5, 0.5)).toBe(
      "inset(0.00px 0.00px 160.00px 0.00px round 24px)"
    );
    expect(formatClipPathInset(null, "16px")).toBe(
      "inset(0.00px 0.00px 0.00px 0.00px round 16px)"
    );
  });

  it("interpolates play/pause SVG paths smoothly from t=0 to t=1", () => {
    const play = interpolatePlayPausePaths(0);
    const mid = interpolatePlayPausePaths(0.5);
    const pause = interpolatePlayPausePaths(1);

    expect(play.left).toMatch(/^M.* Z$/);
    expect(play.right).toMatch(/^M.* Z$/);
    expect(pause.left).not.toBe(play.left);
    expect(pause.right).not.toBe(play.right);
    expect(mid.left).not.toBe(play.left);
    expect(mid.left).not.toBe(pause.left);
    // Clamps out-of-range values
    expect(interpolatePlayPausePaths(-0.5)).toEqual(play);
    expect(interpolatePlayPausePaths(1.5)).toEqual(pause);
  });

  it("evaluates m3EmphasizedEase monotonically between 0 and 1", () => {
    expect(m3EmphasizedEase(0)).toBe(0);
    expect(m3EmphasizedEase(1)).toBe(1);
    expect(m3EmphasizedEase(0.5)).toBeGreaterThan(0.5);
    expect(m3EmphasizedEase(0.25)).toBeLessThan(m3EmphasizedEase(0.75));
  });

  it("produces valid Svelte transition configs for modal, popover, and toast", () => {
    const dummyNode = {} as Element;
    const modal = m3Modal(dummyNode);
    const popover = m3Popover(dummyNode);
    const toast = m3Toast(dummyNode);

    expect(modal.css?.(0, 1)).toContain("opacity: 0");
    expect(modal.css?.(1, 0)).toContain("scale(1.0000)");
    expect(popover.css?.(0.5, 0.5)).toContain("translate3d");
    expect(toast.css?.(1, 0)).toContain("opacity: 1");
  });

  it("generates directional slide, fade, and instant configs in m3CoverSlide", () => {
    const dummyNode = {} as Element;

    const slideInNext = m3CoverSlide(dummyNode, {
      mode: "slide",
      direction: 1,
      phase: "in",
    });
    expect(slideInNext.duration).toBe(320);
    expect(slideInNext.css?.(0, 1)).toContain("translate3d(100.00%, 0, 0)");
    expect(slideInNext.css?.(1, 0)).toContain("translate3d(0.00%, 0, 0)");
    expect(slideInNext.css?.(0, 1)).toContain("z-index: 2");

    const slideOutNext = m3CoverSlide(dummyNode, {
      mode: "slide",
      direction: 1,
      phase: "out",
    });
    expect(slideOutNext.css?.(0, 1)).toContain("translate3d(-35.00%, 0, 0)");
    expect(slideOutNext.css?.(0, 1)).toContain("scale(0.9200)");
    expect(slideOutNext.css?.(0, 1)).toContain("z-index: 1");

    const slideInPrev = m3CoverSlide(dummyNode, {
      mode: "slide",
      direction: -1,
      phase: "in",
    });
    expect(slideInPrev.css?.(0, 1)).toContain("translate3d(-100.00%, 0, 0)");

    const fadeMode = m3CoverSlide(dummyNode, {
      mode: "fade",
      direction: 1,
      phase: "in",
    });
    expect(fadeMode.duration).toBe(180);
    expect(fadeMode.css?.(0.5, 0.5)).toBe("opacity: 0.5000;");

    const noneMode = m3CoverSlide(dummyNode, {
      mode: "none",
      direction: 1,
      phase: "in",
    });
    expect(noneMode.duration).toBe(0);
    expect(noneMode.css?.(0.5, 0.5)).toBe("");
  });
});

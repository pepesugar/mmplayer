import type { TransitionConfig } from "svelte/transition";

export interface RectLike {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface HeroDelta {
  dx: number;
  dy: number;
  sx: number;
  sy: number;
  isValid: boolean;
}

/** Material Design 3 Emphasized Decelerate easing curve */
export const M3_EMPHASIZED_DECEL = "cubic-bezier(0.05, 0.7, 0.1, 1)";

/** Material Design 3 Emphasized Standard easing curve */
export const M3_EMPHASIZED = "cubic-bezier(0.2, 0, 0, 1)";

/**
 * Checks if the user prefers reduced motion in the OS/browser.
 */
export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Solves a CSS cubic-bezier(…, …, …, …) curve as an easing function
 * (Newton-Raphson with bisection fallback — precise, not an approximation).
 */
export function cubicBezierEase(
  x1: number,
  y1: number,
  x2: number,
  y2: number
): (t: number) => number {
  if (x1 === y1 && x2 === y2) return (t: number) => t;
  const cx = 3 * x1;
  const bx = 3 * (x2 - x1) - cx;
  const ax = 1 - cx - bx;
  const cy = 3 * y1;
  const by = 3 * (y2 - y1) - cy;
  const ay = 1 - cy - by;
  const sampleX = (t: number) => ((ax * t + bx) * t + cx) * t;
  const sampleY = (t: number) => ((ay * t + by) * t + cy) * t;
  const sampleDX = (t: number) => (3 * ax * t + 2 * bx) * t + cx;
  return (x: number): number => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let t = x;
    for (let i = 0; i < 8; i++) {
      const err = sampleX(t) - x;
      if (Math.abs(err) < 1e-6) return sampleY(t);
      const d = sampleDX(t);
      if (Math.abs(d) < 1e-6) break;
      t -= err / d;
    }
    // Bisection fallback (curve with flat slope region).
    let lo = 0;
    let hi = 1;
    while (hi - lo > 1e-7) {
      const mid = (lo + hi) / 2;
      if (sampleX(mid) < x) lo = mid;
      else hi = mid;
    }
    return sampleY((lo + hi) / 2);
  };
}

/**
 * Material Design 3 Emphasized easing as a precise cubic-bezier solver.
 */
export const m3EmphasizedEase = cubicBezierEase(0.2, 0, 0, 1);

export interface M3PopOptions {
  duration?: number;
  delay?: number;
  startScale?: number;
  y?: number;
  x?: number;
}

/**
 * Smooth Material Design 3 dialog/modal entrance and exit transition:
 * combines subtle scale, vertical offset, and opacity.
 */
export function m3Modal(
  _node: Element,
  {
    duration = 300,
    delay = 0,
    startScale = 0.94,
    y = 14,
  }: M3PopOptions = {}
): TransitionConfig {
  if (prefersReducedMotion()) {
    return {
      duration: 80,
      delay,
      css: (t) => `opacity: ${t};`,
    };
  }

  return {
    duration,
    delay,
    easing: m3EmphasizedEase,
    css: (t, u) => {
      const scale = startScale + (1 - startScale) * t;
      const ty = y * u;
      return `opacity: ${t}; transform: translate3d(0, ${ty.toFixed(2)}px, 0) scale(${scale.toFixed(4)});`;
    },
  };
}

/**
 * Smooth Material Design 3 popover/menu transition (AudioPanel, AddToPlaylistMenu).
 */
export function m3Popover(
  _node: Element,
  {
    duration = 250, // M3 medium1
    delay = 0,
    startScale = 0.93,
    y = 10,
    x = 0,
  }: M3PopOptions = {}
): TransitionConfig {
  if (prefersReducedMotion()) {
    return {
      duration: 70,
      delay,
      css: (t) => `opacity: ${t};`,
    };
  }

  return {
    duration,
    delay,
    easing: m3EmphasizedEase,
    css: (t, u) => {
      const scale = startScale + (1 - startScale) * t;
      const ty = y * u;
      const tx = x * u;
      return `opacity: ${t}; transform: translate3d(${tx.toFixed(2)}px, ${ty.toFixed(2)}px, 0) scale(${scale.toFixed(4)});`;
    },
  };
}

/**
 * Smooth toast/snackbar slide-up + fade transition.
 */
export function m3Toast(
  _node: Element,
  { duration = 200, y = 16 }: Pick<M3PopOptions, "duration" | "y"> = {}
): TransitionConfig {
  if (prefersReducedMotion()) {
    return {
      duration: 70,
      css: (t) => `opacity: ${t};`,
    };
  }

  return {
    duration,
    easing: m3EmphasizedEase,
    css: (t, u) => {
      const ty = y * u;
      const scale = 0.96 + 0.04 * t;
      return `opacity: ${t}; transform: translate3d(0, ${ty.toFixed(2)}px, 0) scale(${scale.toFixed(4)});`;
    },
  };
}

export interface M3CoverSlideOptions {
  mode?: "none" | "slide" | "fade";
  direction?: 1 | -1;
  phase: "in" | "out";
  duration?: number;
}

/**
 * Material Design 3 album cover transition for fullscreen track switching.
 * - `mode: "slide"`: incoming cover glides from ±100% -> 0% over the receding
 *   outgoing cover (0% -> ∓35% with subtle depth scale), GPU-composited only.
 * - `mode: "fade"` (or `prefers-reduced-motion`): clean crossfade without shift.
 * - `mode: "none"`: instant swap (initial mount or active Hero flight).
 */
export function m3CoverSlide(
  _node: Element,
  {
    mode = "slide",
    direction = 1,
    phase,
    duration = 320,
  }: M3CoverSlideOptions
): TransitionConfig {
  if (mode === "none") {
    return {
      duration: 0,
      css: () => "",
    };
  }

  const reduced = prefersReducedMotion();
  if (mode === "fade" || reduced) {
    return {
      duration: reduced ? 80 : Math.min(duration, 180),
      easing: m3EmphasizedEase,
      css: (t) => `opacity: ${t.toFixed(4)};`,
    };
  }

  return {
    duration,
    easing: m3EmphasizedEase,
    css: (t, u) => {
      if (phase === "in") {
        const tx = direction * 100 * u;
        const scale = 0.96 + 0.04 * t;
        const opacity = 0.72 + 0.28 * t;
        return `z-index: 2; opacity: ${opacity.toFixed(4)}; transform: translate3d(${tx.toFixed(2)}%, 0, 0) scale(${scale.toFixed(4)});`;
      }
      const tx = -direction * 35 * u;
      const scale = 1 - 0.08 * u;
      return `z-index: 1; opacity: ${t.toFixed(4)}; transform: translate3d(${tx.toFixed(2)}%, 0, 0) scale(${scale.toFixed(4)});`;
    },
  };
}

/**
 * Computes FLIP transform delta from `from` rect to `to` rect (assuming transform-origin: top left).
 */
export function computeHeroDelta(from: RectLike, to: RectLike): HeroDelta {
  if (
    from.width <= 0 ||
    from.height <= 0 ||
    to.width <= 0 ||
    to.height <= 0
  ) {
    return { dx: 0, dy: 0, sx: 1, sy: 1, isValid: false };
  }

  return {
    dx: from.left - to.left,
    dy: from.top - to.top,
    sx: from.width / to.width,
    sy: from.height / to.height,
    isValid: true,
  };
}

/**
 * Compensates a pixel border-radius for an initial FLIP scale so the visual
 * corner rounding at frame 0 matches the source element exactly.
 */
export function computeScaledBorderRadius(
  radiusCss: string,
  scale: number
): string {
  const trimmed = radiusCss.trim();
  if (trimmed === "50%" || trimmed === "9999px") {
    return "9999px";
  }
  const pxMatch = /^(\d+(?:\.\d+)?)px$/i.exec(trimmed);
  if (pxMatch && scale > 0.05) {
    const px = Number.parseFloat(pxMatch[1]);
    if (px >= 500) return "9999px";
    return `${(px / scale).toFixed(2)}px`;
  }
  return trimmed || "12px";
}

export interface ClipInsets {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

/**
 * Computes how much `rect` overflows outside `bounds` on each side (in px >= 0).
 */
export function computeClipInsets(rect: RectLike, bounds: RectLike): ClipInsets {
  return {
    top: Math.max(0, bounds.top - rect.top),
    right: Math.max(0, rect.left + rect.width - (bounds.left + bounds.width)),
    bottom: Math.max(0, rect.top + rect.height - (bounds.top + bounds.height)),
    left: Math.max(0, bounds.left - rect.left),
  };
}

/**
 * Formats a CSS `clip-path: inset(...)` value, optionally scaling insets into
 * local unscaled element coordinates when a FLIP scale is applied.
 */
export function formatClipPathInset(
  insets: ClipInsets | null | undefined,
  radiusCss: string,
  sx = 1,
  sy = 1
): string {
  const safeSx = sx > 0.05 ? sx : 1;
  const safeSy = sy > 0.05 ? sy : 1;
  const top = insets ? insets.top / safeSy : 0;
  const right = insets ? insets.right / safeSx : 0;
  const bottom = insets ? insets.bottom / safeSy : 0;
  const left = insets ? insets.left / safeSx : 0;
  return `inset(${top.toFixed(2)}px ${right.toFixed(2)}px ${bottom.toFixed(2)}px ${left.toFixed(2)}px round ${radiusCss})`;
}

type Point = [number, number];

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function lerpPoints(from: Point[], to: Point[], t: number): string {
  const clamped = Math.max(0, Math.min(1, t));
  const cmds = from.map(([x1, y1], i) => {
    const [x2, y2] = to[i];
    const x = lerp(x1, x2, clamped).toFixed(2);
    const y = lerp(y1, y2, clamped).toFixed(2);
    return `${i === 0 ? "M" : "L"}${x} ${y}`;
  });
  return `${cmds.join(" ")} Z`;
}

// Two 4-vertex halves of a Material Rounded Play triangle (24x24 viewBox)
const PLAY_LEFT: Point[] = [
  [7.2, 5.4],
  [13.3, 8.85],
  [13.3, 15.15],
  [7.2, 18.6],
];

const PLAY_RIGHT: Point[] = [
  [13.1, 8.75],
  [18.9, 12.0],
  [18.9, 12.0],
  [13.1, 15.25],
];

// Two vertical Pause bars (24x24 viewBox)
const PAUSE_LEFT: Point[] = [
  [6.4, 5.5],
  [10.2, 5.5],
  [10.2, 18.5],
  [6.4, 18.5],
];

const PAUSE_RIGHT: Point[] = [
  [13.8, 5.5],
  [17.6, 5.5],
  [17.6, 18.5],
  [13.8, 18.5],
];

/**
 * Interpolates two SVG paths between Play (`t = 0`) and Pause (`t = 1`).
 */
export function interpolatePlayPausePaths(t: number): {
  left: string;
  right: string;
} {
  return {
    left: lerpPoints(PLAY_LEFT, PAUSE_LEFT, t),
    right: lerpPoints(PLAY_RIGHT, PAUSE_RIGHT, t),
  };
}

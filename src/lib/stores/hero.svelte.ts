import {
  computeClipInsets,
  prefersReducedMotion,
  type ClipInsets,
  type RectLike,
} from "$lib/utils/motion";

export interface HeroCoverMeta {
  coverUrl: string | null;
  coverUrls?: string[];
  placeholderIcon?: string;
  circular?: boolean;
  alt?: string;
}

export interface PendingHeroSource {
  key: string;
  rect: RectLike;
  clip: ClipInsets;
  borderRadius: string;
  meta: HeroCoverMeta;
  capturedAt: number;
}

export interface ActiveHeroFlight {
  id: number;
  key: string;
  direction: "expand" | "collapse";
  fromRect: RectLike;
  toRect: RectLike;
  fromClip: ClipInsets | null;
  toClip: ClipInsets | null;
  fromRadius: string;
  toRadius: string;
  meta: HeroCoverMeta;
  durationMs: number;
}

const PENDING_TTL_MS = 600;
const ZERO_CLIP: ClipInsets = { top: 0, right: 0, bottom: 0, left: 0 };

function readElementRect(el: HTMLElement): RectLike {
  const r = el.getBoundingClientRect();
  return {
    left: r.left,
    top: r.top,
    width: r.width,
    height: r.height,
  };
}

function readBorderRadius(el: HTMLElement, circular?: boolean): string {
  if (circular) return "9999px";
  if (typeof window === "undefined") return "12px";
  const computed = window.getComputedStyle(el).borderRadius;
  return computed && computed !== "0px" ? computed : "12px";
}

/**
 * Finds the visible clipping bounds of an element by intersecting the viewport
 * with any ancestor scroll/overflow containers (`overflow: auto|scroll|hidden|clip`).
 */
function readVisibleClipBounds(el: HTMLElement): RectLike {
  if (typeof window === "undefined") {
    return readElementRect(el);
  }

  let left = 0;
  let top = 0;
  let right = window.innerWidth;
  let bottom = window.innerHeight;

  let parent = el.parentElement;
  while (parent && parent !== document.documentElement) {
    const style = window.getComputedStyle(parent);
    const ox = style.overflowX;
    const oy = style.overflowY;
    if (
      ox === "auto" ||
      ox === "scroll" ||
      ox === "hidden" ||
      ox === "clip" ||
      oy === "auto" ||
      oy === "scroll" ||
      oy === "hidden" ||
      oy === "clip"
    ) {
      const r = parent.getBoundingClientRect();
      left = Math.max(left, r.left);
      top = Math.max(top, r.top);
      right = Math.min(right, r.right);
      bottom = Math.min(bottom, r.bottom);
    }
    parent = parent.parentElement;
  }

  return {
    left,
    top,
    width: Math.max(0, right - left),
    height: Math.max(0, bottom - top),
  };
}

function isRectVisibleInBounds(rect: RectLike, bounds: RectLike): boolean {
  if (rect.width <= 0 || rect.height <= 0) return false;
  if (bounds.width <= 0 || bounds.height <= 0) return false;
  const visibleW =
    Math.min(rect.left + rect.width, bounds.left + bounds.width) -
    Math.max(rect.left, bounds.left);
  const visibleH =
    Math.min(rect.top + rect.height, bounds.top + bounds.height) -
    Math.max(rect.top, bounds.top);
  return visibleW > 8 && visibleH > 8;
}

export class HeroTransitionStore {
  activeFlight = $state<ActiveHeroFlight | null>(null);
  private pendingSource = $state<PendingHeroSource | null>(null);
  private mountedTargetCounts = $state<Record<string, number>>({});
  private targetEntries = new Map<
    string,
    { element: HTMLElement; meta: HeroCoverMeta }
  >();
  private nextFlightId = 1;

  /**
   * Captures the starting rect of a source cover right before navigation/opening.
   */
  captureSource(
    key: string,
    element: HTMLElement | null | undefined,
    meta: HeroCoverMeta
  ): void {
    if (!element || prefersReducedMotion()) {
      this.pendingSource = null;
      return;
    }

    const rect = readElementRect(element);
    if (rect.width <= 0 || rect.height <= 0) {
      this.pendingSource = null;
      return;
    }

    if (this.activeFlight && this.activeFlight.key !== key) {
      this.activeFlight = null;
    }

    const clipBounds = readVisibleClipBounds(element);
    const clip = computeClipInsets(rect, clipBounds);

    this.pendingSource = {
      key,
      rect,
      clip,
      borderRadius: readBorderRadius(element, meta.circular),
      meta,
      capturedAt: Date.now(),
    };
  }

  /**
   * Convenience helper to capture a source element by its `data-hero-source` attribute.
   */
  captureSourceByKey(key: string, meta: HeroCoverMeta): void {
    if (typeof document === "undefined") return;
    const el = document.querySelector<HTMLElement>(
      `[data-hero-source="${CSS.escape(key)}"]`
    );
    this.captureSource(key, el, meta);
  }

  /**
   * Registers a mounted destination cover element and, if a matching source
   * was just captured, starts the expand hero flight.
   */
  registerTarget(
    key: string,
    element: HTMLElement,
    meta: HeroCoverMeta
  ): () => void {
    this.targetEntries.set(key, { element, meta });
    this.mountedTargetCounts[key] = (this.mountedTargetCounts[key] ?? 0) + 1;

    const pending = this.pendingSource;
    if (
      pending &&
      pending.key === key &&
      Date.now() - pending.capturedAt <= PENDING_TTL_MS &&
      !prefersReducedMotion()
    ) {
      this.pendingSource = null;
      const toRect = readElementRect(element);
      if (toRect.width > 0 && toRect.height > 0) {
        const mergedMeta: HeroCoverMeta = {
          coverUrl: meta.coverUrl ?? pending.meta.coverUrl,
          coverUrls:
            meta.coverUrls && meta.coverUrls.length > 0
              ? meta.coverUrls
              : pending.meta.coverUrls,
          placeholderIcon: meta.placeholderIcon ?? pending.meta.placeholderIcon,
          circular: meta.circular ?? pending.meta.circular,
          alt: meta.alt ?? pending.meta.alt,
        };
        this.targetEntries.set(key, { element, meta: mergedMeta });
        this.activeFlight = {
          id: this.nextFlightId++,
          key,
          direction: "expand",
          fromRect: pending.rect,
          toRect,
          fromClip: pending.clip,
          toClip: ZERO_CLIP,
          fromRadius: pending.borderRadius,
          toRadius: readBorderRadius(element, mergedMeta.circular),
          meta: mergedMeta,
          durationMs: 320,
        };
      }
    }

    let cleaned = false;
    return () => {
      if (cleaned) return;
      cleaned = true;
      const current = this.targetEntries.get(key);
      if (current && current.element === element) {
        this.targetEntries.delete(key);
      }
      const nextCount = (this.mountedTargetCounts[key] ?? 0) - 1;
      if (nextCount <= 0) {
        delete this.mountedTargetCounts[key];
      } else {
        this.mountedTargetCounts[key] = nextCount;
      }
    };
  }

  /**
   * Starts a collapse (return) hero flight from a currently mounted target cover
   * back to its `[data-hero-source="<key>"]` element if still visible in its scroll container.
   */
  startReturnFlight(key: string, metaOverride?: HeroCoverMeta): boolean {
    if (typeof document === "undefined" || prefersReducedMotion()) {
      return false;
    }

    const entry = this.targetEntries.get(key);
    const toEl = document.querySelector<HTMLElement>(
      `[data-hero-source="${CSS.escape(key)}"]`
    );
    if (!entry || !toEl) return false;

    const fromEl = entry.element;
    const meta = metaOverride ?? entry.meta;
    const fromRect = readElementRect(fromEl);
    const toRect = readElementRect(toEl);
    const clipBounds = readVisibleClipBounds(toEl);
    if (
      fromRect.width <= 0 ||
      fromRect.height <= 0 ||
      !isRectVisibleInBounds(toRect, clipBounds)
    ) {
      return false;
    }

    this.activeFlight = {
      id: this.nextFlightId++,
      key,
      direction: "collapse",
      fromRect,
      toRect,
      fromClip: ZERO_CLIP,
      toClip: computeClipInsets(toRect, clipBounds),
      fromRadius: readBorderRadius(fromEl, meta.circular),
      toRadius: readBorderRadius(toEl, meta.circular),
      meta,
      durationMs: 260,
    };
    return true;
  }

  /**
   * Completes the active flight (if its id matches) and reveals underlying covers.
   */
  completeFlight(flightId: number): void {
    if (this.activeFlight && this.activeFlight.id === flightId) {
      this.activeFlight = null;
    }
  }

  /**
   * Cancels any active or pending hero transition.
   */
  reset(): void {
    this.activeFlight = null;
    this.pendingSource = null;
  }

  /**
   * Returns true if there is a fresh pending hero source waiting for its target.
   */
  hasPending(key?: string): boolean {
    if (!this.pendingSource) return false;
    if (Date.now() - this.pendingSource.capturedAt > PENDING_TTL_MS) {
      return false;
    }
    return key ? this.pendingSource.key === key : true;
  }

  /**
   * Returns true while an expand hero transition is either pending or actively flying.
   */
  isExpandActive(): boolean {
    return this.hasPending() || this.activeFlight?.direction === "expand";
  }

  /**
   * Returns true if a source cover should be visually hidden because it is
   * currently in use by a pending transition, an active flight, or a mounted
   * destination (modal / fullscreen player).
   */
  isCoverHidden(key: string | undefined): boolean {
    if (!key) return false;
    return (
      this.activeFlight?.key === key ||
      this.hasPending(key) ||
      (this.mountedTargetCounts[key] ?? 0) > 0
    );
  }

  /**
   * Returns true if a destination cover should be visually hidden (both before
   * the expand flight starts on frame 0 and while the flight is running).
   */
  isTargetHidden(key: string | undefined): boolean {
    if (!key) return false;
    return this.activeFlight?.key === key || this.hasPending(key);
  }
}

export const heroStore = new HeroTransitionStore();

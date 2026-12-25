import type { Track } from "$lib/types";
import { playlistMenuStore } from "./playlistMenu.svelte";

export interface TrackMenuRequest {
  track: Track;
  /** Track list context used by "Воспроизвести" (defaults to `[track]`). */
  tracks?: Track[];
  /** Index of `track` within `tracks` (defaults to `0`). */
  index?: number;
  /** Custom playlist ID when invoked inside a custom playlist (enables remove action). */
  playlistId?: string | null;
  /** Optional custom play callback (e.g. QueuePanel jumping by queue index). */
  onPlay?: () => void;
}

export type TrackMenuAlign = "cursor" | "button";

export interface TrackMenuSnapshot {
  request: TrackMenuRequest;
  anchorX: number;
  anchorY: number;
  align: TrackMenuAlign;
}

const MENU_WIDTH = 224;
const MENU_HEIGHT_DEFAULT = 300;
const MENU_HEIGHT_WITH_REMOVE = 344;
const VIEWPORT_MARGIN = 12;

/**
 * Pure positioning helper that keeps the track context menu inside the viewport
 * for both button-anchored (`...`) and pointer-anchored (right-click) openings.
 */
export function computeTrackMenuPosition(
  anchorX: number,
  anchorY: number,
  viewportWidth: number,
  viewportHeight: number,
  align: TrackMenuAlign,
  hasRemoveFromPlaylist = false
): { left: number; top: number } {
  const height = hasRemoveFromPlaylist
    ? MENU_HEIGHT_WITH_REMOVE
    : MENU_HEIGHT_DEFAULT;

  let left: number;
  if (align === "button") {
    left = anchorX - MENU_WIDTH + 32;
  } else {
    left =
      anchorX + MENU_WIDTH > viewportWidth - VIEWPORT_MARGIN
        ? anchorX - MENU_WIDTH
        : anchorX;
  }
  left = Math.max(
    VIEWPORT_MARGIN,
    Math.min(left, viewportWidth - MENU_WIDTH - VIEWPORT_MARGIN)
  );

  let top: number;
  if (anchorY + height > viewportHeight - VIEWPORT_MARGIN) {
    top =
      align === "button"
        ? Math.max(VIEWPORT_MARGIN, anchorY - height - 40)
        : Math.max(VIEWPORT_MARGIN, anchorY - height);
  } else {
    top = Math.max(VIEWPORT_MARGIN, anchorY);
  }

  return { left, top };
}

const EDITABLE_INPUT_TYPES = new Set([
  "text",
  "search",
  "url",
  "tel",
  "email",
  "password",
  "number",
  "",
]);

export type ContextMenuTargetLike =
  | EventTarget
  | {
      tagName?: string;
      type?: string;
      isContentEditable?: boolean;
    }
  | null;

/**
 * Returns true only for text-editable targets where the native browser context
 * menu (Copy/Paste/Select All) is useful; everywhere else returns false so the
 * desktop app suppresses the default WebView2 browser context menu.
 */
export function shouldAllowNativeContextMenu(
  target: ContextMenuTargetLike
): boolean {
  if (!target || typeof target !== "object") return false;
  const el = target as {
    tagName?: string;
    type?: string;
    isContentEditable?: boolean;
  };
  if (el.isContentEditable) return true;
  const tag = el.tagName?.toUpperCase();
  if (tag === "TEXTAREA") return true;
  if (tag === "INPUT") {
    const inputType = (el.type ?? "text").toLowerCase();
    return EDITABLE_INPUT_TYPES.has(inputType);
  }
  return false;
}

export class TrackMenuStore {
  isOpen = $state<boolean>(false);
  request = $state<TrackMenuRequest | null>(null);
  anchorX = $state<number>(0);
  anchorY = $state<number>(0);
  align = $state<TrackMenuAlign>("cursor");

  openFromButton(request: TrackMenuRequest, event: MouseEvent): void {
    event.stopPropagation();
    playlistMenuStore.close();
    const rect = (
      event.currentTarget as HTMLElement | null
    )?.getBoundingClientRect();
    this.request = request;
    this.anchorX = rect ? rect.left : event.clientX;
    this.anchorY = rect ? rect.bottom + 6 : event.clientY + 6;
    this.align = "button";
    this.isOpen = true;
  }

  openAtCursor(request: TrackMenuRequest, event: MouseEvent): void {
    event.preventDefault();
    event.stopPropagation();
    playlistMenuStore.close();
    this.request = request;
    this.anchorX = event.clientX;
    this.anchorY = event.clientY;
    this.align = "cursor";
    this.isOpen = true;
  }

  reopen(snapshot: TrackMenuSnapshot): void {
    playlistMenuStore.close();
    this.request = snapshot.request;
    this.anchorX = snapshot.anchorX;
    this.anchorY = snapshot.anchorY;
    this.align = snapshot.align;
    this.isOpen = true;
  }

  close(): void {
    this.isOpen = false;
    this.request = null;
  }
}

export const trackMenuStore = new TrackMenuStore();

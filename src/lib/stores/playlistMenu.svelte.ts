export type PlaylistMenuPlacement = "miniplayer" | "replace" | "button";

export interface AnchorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface PlaylistMenuPosition {
  left: number;
  top: number;
  flippedUp: boolean;
}

export const PLAYLIST_MENU_WIDTH = 288;
const PLAYLIST_MENU_MARGIN = 12;
const PLAYLIST_MENU_GAP = 8;
const PLAYLIST_MENU_HEADER_H = 60;
const PLAYLIST_MENU_LIST_PAD = 8;
const PLAYLIST_MENU_ROW_H = 40;
const PLAYLIST_MENU_LIST_MAX = 224;
const PLAYLIST_MENU_FOOTER_H = 65;

/**
 * Estimates panel height from the number of playlists before DOM measurement
 * completes, preventing any initial jump when flipping near viewport edges.
 */
export function estimatePlaylistMenuHeight(playlistCount: number): number {
  const rowsHeight =
    playlistCount > 0
      ? Math.min(playlistCount * PLAYLIST_MENU_ROW_H, PLAYLIST_MENU_LIST_MAX)
      : 32;
  return (
    PLAYLIST_MENU_HEADER_H +
    PLAYLIST_MENU_LIST_PAD +
    rowsHeight +
    PLAYLIST_MENU_FOOTER_H
  );
}

/**
 * Pure positioning helper for AddToPlaylistMenu in "replace" (context menu
 * replacement) and "button" (anchored to a clicked "+" / playlist button) modes.
 * "miniplayer" mode uses fixed CSS docking (bottom-22 right-4) matching AudioPanel.
 */
export function computePlaylistMenuPosition(
  placement: Exclude<PlaylistMenuPlacement, "miniplayer">,
  anchor: AnchorRect,
  viewportWidth: number,
  viewportHeight: number,
  panelHeight: number,
  panelWidth = PLAYLIST_MENU_WIDTH
): PlaylistMenuPosition {
  const clampedHeight = Math.max(120, panelHeight);

  if (placement === "replace") {
    const left = Math.max(
      PLAYLIST_MENU_MARGIN,
      Math.min(anchor.left, viewportWidth - panelWidth - PLAYLIST_MENU_MARGIN)
    );
    const top = Math.max(
      PLAYLIST_MENU_MARGIN,
      Math.min(anchor.top, viewportHeight - clampedHeight - PLAYLIST_MENU_MARGIN)
    );
    return { left, top, flippedUp: false };
  }

  // Button-anchored: right-align panel with button right edge, keep in viewport.
  const rawLeft = anchor.right - panelWidth;
  const left = Math.max(
    PLAYLIST_MENU_MARGIN,
    Math.min(rawLeft, viewportWidth - panelWidth - PLAYLIST_MENU_MARGIN)
  );

  const belowTop = anchor.bottom + PLAYLIST_MENU_GAP;
  const aboveTop = anchor.top - PLAYLIST_MENU_GAP - clampedHeight;

  if (belowTop + clampedHeight <= viewportHeight - PLAYLIST_MENU_MARGIN) {
    return { left, top: Math.max(PLAYLIST_MENU_MARGIN, belowTop), flippedUp: false };
  }
  if (aboveTop >= PLAYLIST_MENU_MARGIN) {
    return { left, top: aboveTop, flippedUp: true };
  }

  const fallbackTop = Math.max(
    PLAYLIST_MENU_MARGIN,
    viewportHeight - clampedHeight - PLAYLIST_MENU_MARGIN
  );
  return {
    left,
    top: fallbackTop,
    flippedUp: fallbackTop < anchor.top,
  };
}

export class PlaylistMenuStore {
  trackId = $state<number | null>(null);
  placement = $state<PlaylistMenuPlacement>("button");
  anchorRect = $state<AnchorRect>({ left: 240, top: 240, right: 280, bottom: 280 });
  private onBack = $state<(() => void) | null>(null);

  isOpen = $derived(this.trackId !== null);
  canGoBack = $derived(this.onBack !== null);

  open(trackId: number, event?: MouseEvent): void {
    this.trackId = trackId;
    this.placement = "button";
    this.onBack = null;
    if (event) {
      const rect = (
        event.currentTarget as HTMLElement | null
      )?.getBoundingClientRect();
      if (rect) {
        this.anchorRect = {
          left: rect.left,
          top: rect.top,
          right: rect.right,
          bottom: rect.bottom,
        };
      } else {
        this.anchorRect = {
          left: event.clientX,
          top: event.clientY,
          right: event.clientX,
          bottom: event.clientY,
        };
      }
    } else {
      this.anchorRect = { left: 240, top: 240, right: 280, bottom: 280 };
    }
  }

  openFromMiniPlayer(trackId: number): void {
    this.trackId = trackId;
    this.placement = "miniplayer";
    this.onBack = null;
  }

  openReplacingMenu(
    trackId: number,
    left: number,
    top: number,
    onBack?: () => void
  ): void {
    this.trackId = trackId;
    this.placement = "replace";
    this.anchorRect = { left, top, right: left, bottom: top };
    this.onBack = onBack ?? null;
  }

  goBack(): void {
    const callback = this.onBack;
    this.close();
    callback?.();
  }

  close(): void {
    this.trackId = null;
    this.onBack = null;
  }
}

export const playlistMenuStore = new PlaylistMenuStore();

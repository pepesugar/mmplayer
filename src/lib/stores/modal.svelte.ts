import { heroStore } from "$lib/stores/hero.svelte";
import type { ArtistTab, FavoritesTab, ModalEntry, ReleaseKind, SettingsTab } from "$lib/types";

export const MODAL_TOP_BAR_ZONE_PX = 56;
export const MODAL_SCROLL_HIDE_THRESHOLD_PX = 12;

/**
 * Возвращает true, если прокручиваемая область модального окна заходит под
 * плавающую верхнюю панель (крестик/назад) и пользователь прокрутил вниз —
 * в этом случае плавающие кнопки скрываются, чтобы не перекрывать контент.
 */
export function shouldHideModalTopBar(
  scrollTop: number,
  scrollerTop: number,
  dialogTop: number
): boolean {
  return (
    scrollerTop - dialogTop < MODAL_TOP_BAR_ZONE_PX &&
    scrollTop > MODAL_SCROLL_HIDE_THRESHOLD_PX
  );
}

export class ModalStore {
  stack = $state<ModalEntry[]>([]);

  current = $derived<ModalEntry | null>(
    this.stack.length > 0 ? this.stack[this.stack.length - 1] : null
  );

  isOpen = $derived(this.stack.length > 0);
  canGoBack = $derived(this.stack.length > 1);

  /**
   * Opens a modal entry. If another modal is already open, pushes onto the
   * navigation stack so the single modal container swaps content with an
   * `arrow_back` button instead of stacking overlapping dialogs.
   */
  push(entry: ModalEntry): void {
    const top = this.current;
    if (top && isSameEntry(top, entry)) {
      return;
    }
    this.stack = [...this.stack, entry];
  }

  openRelease(releaseId: string, kind: ReleaseKind, tab?: FavoritesTab): void {
    this.push(tab ? { type: "release", releaseId, kind, tab } : { type: "release", releaseId, kind });
  }

  setReleaseTab(tab: FavoritesTab): void {
    const top = this.current;
    if (!top || top.type !== "release") return;
    this.stack = [...this.stack.slice(0, -1), { ...top, tab }];
  }

  openArtist(artistId: number, tab: ArtistTab = "tracks"): void {
    this.push({ type: "artist", artistId, tab });
  }

  openTrackInfo(trackId: number): void {
    this.push({ type: "trackInfo", trackId });
  }

  openSettings(tab: SettingsTab = "themes"): void {
    // Settings is a top-level destination; replace if already in settings, otherwise push
    if (this.current?.type === "settings") {
      this.stack = [
        ...this.stack.slice(0, -1),
        { type: "settings", tab },
      ];
      return;
    }
    this.push({ type: "settings", tab });
  }

  setArtistTab(tab: ArtistTab): void {
    const top = this.current;
    if (!top || top.type !== "artist") return;
    this.stack = [...this.stack.slice(0, -1), { ...top, tab }];
  }

  setSettingsTab(tab: SettingsTab): void {
    const top = this.current;
    if (!top || top.type !== "settings") return;
    this.stack = [...this.stack.slice(0, -1), { ...top, tab }];
  }

  back(): void {
    if (this.stack.length <= 1) {
      this.close();
      return;
    }
    this.stack = this.stack.slice(0, -1);
  }

  close(): void {
    const top = this.current;
    if (top) {
      if (top.type === "release") {
        heroStore.startReturnFlight(`release:${top.kind}:${top.releaseId}`);
      } else if (top.type === "artist") {
        heroStore.startReturnFlight(`artist:${top.artistId}`);
      }
    }
    this.stack = [];
  }
}

function isSameEntry(a: ModalEntry, b: ModalEntry): boolean {
  if (a.type !== b.type) return false;
  if (a.type === "release" && b.type === "release") {
    return a.releaseId === b.releaseId && a.kind === b.kind;
  }
  if (a.type === "artist" && b.type === "artist") {
    return a.artistId === b.artistId && a.tab === b.tab;
  }
  if (a.type === "trackInfo" && b.type === "trackInfo") {
    return a.trackId === b.trackId;
  }
  if (a.type === "settings" && b.type === "settings") {
    return a.tab === b.tab;
  }
  return false;
}

export const modalStore = new ModalStore();

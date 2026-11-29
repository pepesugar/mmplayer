export class PlaylistMenuStore {
  trackId = $state<number | null>(null);
  anchorX = $state<number>(0);
  anchorY = $state<number>(0);

  isOpen = $derived(this.trackId !== null);

  open(trackId: number, event?: MouseEvent): void {
    this.trackId = trackId;
    if (event) {
      const rect = (event.currentTarget as HTMLElement | null)?.getBoundingClientRect();
      this.anchorX = rect ? rect.left : event.clientX;
      this.anchorY = rect ? rect.bottom + 8 : event.clientY + 8;
    } else {
      this.anchorX = 240;
      this.anchorY = 240;
    }
  }

  close(): void {
    this.trackId = null;
  }
}

export const playlistMenuStore = new PlaylistMenuStore();

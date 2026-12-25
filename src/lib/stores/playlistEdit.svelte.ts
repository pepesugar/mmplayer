export type PlaylistEditorState =
  | { mode: "create" }
  | { mode: "edit"; playlistId: string };

/**
 * Состояние меню управления плейлистом и связанных диалогов:
 * единый редактор (создание / редактирование) и подтверждение удаления.
 */
export class PlaylistEditStore {
  playlistId = $state<string | null>(null);
  anchorX = $state<number>(0);
  anchorY = $state<number>(0);

  /** Активный режим диалога создания/редактирования плейлиста. */
  editor = $state<PlaylistEditorState | null>(null);
  /** Плейлист, для которого открыто подтверждение удаления. */
  confirmDeleteFor = $state<string | null>(null);

  isOpen = $derived(this.playlistId !== null);

  open(playlistId: string, event?: MouseEvent): void {
    this.playlistId = playlistId;
    if (event) {
      const rect = (
        event.currentTarget as HTMLElement | null
      )?.getBoundingClientRect();
      this.anchorX = rect ? rect.left : event.clientX;
      this.anchorY = rect ? rect.bottom + 8 : event.clientY + 8;
    } else {
      this.anchorX = 280;
      this.anchorY = 200;
    }
  }

  close(): void {
    this.playlistId = null;
  }

  openCreate(): void {
    this.close();
    this.editor = { mode: "create" };
  }

  openEdit(playlistId: string): void {
    this.close();
    this.editor = { mode: "edit", playlistId };
  }

  closeEditor(): void {
    this.editor = null;
  }

  requestDelete(playlistId: string): void {
    this.confirmDeleteFor = playlistId;
    this.close();
  }

  closeDelete(): void {
    this.confirmDeleteFor = null;
  }
}

export const playlistEditStore = new PlaylistEditStore();

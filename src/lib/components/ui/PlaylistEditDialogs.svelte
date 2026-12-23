<script lang="ts">
  import { fade } from "svelte/transition";
  import { scale } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { trapTab } from "$lib/utils/focusA11y";

  const renamedPlaylist = $derived(
    playlistEditStore.renameFor === null
      ? null
      : libraryStore.playlists.find((p) => p.id === playlistEditStore.renameFor) ??
          null
  );
  const deletedPlaylist = $derived(
    playlistEditStore.confirmDeleteFor === null
      ? null
      : libraryStore.playlists.find((p) => p.id === playlistEditStore.confirmDeleteFor) ??
          null
  );

  let renameValue = $state("");
  let renameInput = $state<HTMLInputElement | null>(null);
  let renameEl = $state<HTMLDivElement | null>(null);
  let deleteEl = $state<HTMLDivElement | null>(null);

  // Focus trap + Esc для обоих диалогов.
  function dialogKeydown(
    event: KeyboardEvent,
    root: HTMLDivElement | null,
    close: () => void
  ) {
    if (event.key === "Escape") {
      event.stopPropagation();
      close();
      return;
    }
    trapTab(event, root);
  }

  // При открытии диалога переименования подставляем текущее имя.
  $effect(() => {
    if (renamedPlaylist && playlistEditStore.renameFor) {
      renameValue = renamedPlaylist.name;
      queueMicrotask(() => {
        renameInput?.focus();
        renameInput?.select();
      });
    }
  });

  function submitRename(event: SubmitEvent) {
    event.preventDefault();
    const playlistId = playlistEditStore.renameFor;
    if (!playlistId) return;
    libraryStore.renamePlaylist(playlistId, renameValue);
    playlistEditStore.closeRename();
  }

  function confirmDelete() {
    const playlistId = playlistEditStore.confirmDeleteFor;
    if (!playlistId) return;
    libraryStore.deletePlaylist(playlistId);
    playlistEditStore.closeDelete();
    // Если удалённый плейлист открыт в модалке релиза — закрываем её.
    const top = modalStore.current;
    if (
      top?.type === "release" &&
      top.kind === "playlist" &&
      top.releaseId === playlistId
    ) {
      modalStore.close();
    }
  }

  // При открытии диалога удаления фокус ставится на безопасную кнопку «Отмена».
  let deleteCancel = $state<HTMLButtonElement | null>(null);
  $effect(() => {
    if (deletedPlaylist) {
      queueMicrotask(() => deleteCancel?.focus());
    }
  });
</script>

{#if renamedPlaylist}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-[60] flex items-center justify-center bg-black/64"
    in:fade={{ duration: 140 }}
    out:fade={{ duration: 120 }}
    onclick={() => playlistEditStore.closeRename()}
  >
    <div
      class="w-[360px] max-w-[calc(100vw-48px)] rounded-[var(--md-sys-shape-dialog)] border p-6 shadow-2xl"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      in:scale={{ duration: 170, start: 0.94 }}
      out:scale={{ duration: 120, start: 0.96 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) =>
        dialogKeydown(e, renameEl, () => playlistEditStore.closeRename())}
      bind:this={renameEl}
      role="dialog"
      aria-modal="true"
      aria-label="Переименовать плейлист"
      tabindex="-1"
    >
      <h3 class="mb-4 text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
        Переименовать плейлист
      </h3>
      <form onsubmit={submitRename}>
        <input
          bind:this={renameInput}
          bind:value={renameValue}
          type="text"
          maxlength="80"
          required
          class="mb-4 w-full rounded-[var(--md-sys-shape-text-field)] border px-4 py-3 text-sm outline-none"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
          aria-label="Новое название плейлиста"
        />
        <div class="flex justify-end gap-2">
          <button
            type="button"
            class="rounded-[var(--md-sys-shape-button-small)] px-4 py-2 text-sm font-semibold transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: var(--md-sys-color-primary);"
            onclick={() => playlistEditStore.closeRename()}
          >
            Отмена
          </button>
          <button
            type="submit"
            class="rounded-[var(--md-sys-shape-button-small)] px-4 py-2 text-sm font-semibold transition-colors disabled:opacity-40"
            style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
            disabled={!renameValue.trim()}
          >
            Сохранить
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

{#if deletedPlaylist}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-[60] flex items-center justify-center bg-black/64"
    in:fade={{ duration: 140 }}
    out:fade={{ duration: 120 }}
    onclick={() => playlistEditStore.closeDelete()}
  >
    <div
      class="w-[360px] max-w-[calc(100vw-48px)] rounded-[var(--md-sys-shape-dialog)] border p-6 shadow-2xl"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      in:scale={{ duration: 170, start: 0.94 }}
      out:scale={{ duration: 120, start: 0.96 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) =>
        dialogKeydown(e, deleteEl, () => playlistEditStore.closeDelete())}
      bind:this={deleteEl}
      role="dialog"
      aria-modal="true"
      aria-label="Удалить плейлист"
      tabindex="-1"
    >
      <div class="mb-4 flex items-start gap-3">
        <Icon name="delete" size={22} class="mt-1 shrink-0" />
        <div class="min-w-0">
          <h3 class="text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
            Удалить плейлист?
          </h3>
          <p class="mt-2 text-sm" style="color: var(--md-sys-color-on-surface-variant);">
            «{deletedPlaylist.name}» и все треки в нём будут удалены безвозвратно.
          </p>
        </div>
      </div>
      <div class="flex justify-end gap-2">
        <button
          type="button"
          bind:this={deleteCancel}
          class="rounded-[var(--md-sys-shape-button-small)] px-4 py-2 text-sm font-semibold transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          style="color: var(--md-sys-color-primary);"
          onclick={() => playlistEditStore.closeDelete()}
        >
          Отмена
        </button>
        <button
          type="button"
          class="rounded-[var(--md-sys-shape-button-small)] px-4 py-2 text-sm font-semibold transition-colors"
          style="background-color: var(--md-sys-color-error); color: var(--md-sys-color-on-error);"
          onclick={confirmDelete}
        >
          Удалить
        </button>
      </div>
    </div>
  </div>
{/if}

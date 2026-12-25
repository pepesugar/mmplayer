<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { api } from "$lib/api/client";
  import CoverArt from "$lib/components/ui/CoverArt.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { trapTab } from "$lib/utils/focusA11y";
  import { m3Modal } from "$lib/utils/motion";

  const editor = $derived(playlistEditStore.editor);
  const isCreate = $derived(editor?.mode === "create");
  const editedPlaylist = $derived(
    editor?.mode === "edit"
      ? (libraryStore.playlists.find((p) => p.id === editor.playlistId) ?? null)
      : null
  );
  const editorVisible = $derived(
    editor !== null && (editor.mode === "create" || editedPlaylist !== null)
  );

  const deletedPlaylist = $derived(
    playlistEditStore.confirmDeleteFor === null
      ? null
      : (libraryStore.playlists.find(
          (p) => p.id === playlistEditStore.confirmDeleteFor
        ) ?? null)
  );

  let nameValue = $state("");
  let descriptionValue = $state("");
  let pendingCoverPath = $state<string | null>(null);
  let pendingCoverPreviewUrl = $state<string | null>(null);
  let coverCleared = $state(false);
  let formError = $state<string | null>(null);
  let saving = $state(false);

  let nameInput = $state<HTMLInputElement | null>(null);
  let editorEl = $state<HTMLDivElement | null>(null);
  let deleteEl = $state<HTMLDivElement | null>(null);

  const hasRemovableCover = $derived(
    Boolean(pendingCoverPath) ||
      (!isCreate && Boolean(editedPlaylist?.customCoverUrl) && !coverCleared)
  );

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

  // Инициализация полей при открытии окна создания/редактирования.
  $effect(() => {
    if (!editor) return;
    formError = null;
    saving = false;
    pendingCoverPath = null;
    pendingCoverPreviewUrl = null;
    coverCleared = false;

    if (editor.mode === "create") {
      nameValue = "";
      descriptionValue = "";
    } else {
      const target = libraryStore.playlists.find((p) => p.id === editor.playlistId);
      nameValue = target?.name ?? "";
      descriptionValue = target?.description ?? "";
    }

    queueMicrotask(() => {
      nameInput?.focus();
      if (editor.mode === "edit") {
        nameInput?.select();
      }
    });
  });

  async function handlePickCover() {
    if (saving) return;
    const picked = await api.pickCoverImage();
    if (!picked) return;
    const preview = await api.readCoverImagePreview(picked);
    if (!preview) {
      formError = "Не удалось прочитать выбранное изображение";
      return;
    }
    pendingCoverPath = picked;
    pendingCoverPreviewUrl = preview;
    coverCleared = false;
    formError = null;
  }

  function handleClearCover() {
    if (saving || !hasRemovableCover) return;
    pendingCoverPath = null;
    pendingCoverPreviewUrl = null;
    coverCleared = true;
  }

  async function submitEditor(event: SubmitEvent) {
    event.preventDefault();
    if (!editor || saving) return;
    const trimmedName = nameValue.trim();
    if (!trimmedName) {
      formError = "Название плейлиста не может быть пустым";
      nameInput?.focus();
      return;
    }

    saving = true;
    formError = null;

    if (editor.mode === "create") {
      const result = await libraryStore.createPlaylistWithDetails({
        name: trimmedName,
        description: descriptionValue,
        coverImagePath: pendingCoverPath,
        coverPreviewUrl: pendingCoverPreviewUrl,
      });
      saving = false;
      if (result.error || !result.playlist) {
        formError = result.error ?? "Не удалось создать плейлист";
        return;
      }
      playlistEditStore.closeEditor();
      modalStore.openRelease(result.playlist.id, "playlist");
      return;
    }

    if (!editedPlaylist) {
      saving = false;
      playlistEditStore.closeEditor();
      return;
    }

    const coverAction = pendingCoverPath
      ? { set: pendingCoverPath, previewUrl: pendingCoverPreviewUrl }
      : coverCleared
        ? ("clear" as const)
        : ("keep" as const);

    const result = await libraryStore.updatePlaylistDetails(editedPlaylist.id, {
      name: trimmedName,
      description: descriptionValue,
      coverAction,
    });
    saving = false;
    if (!result.ok) {
      formError = result.error ?? "Не удалось сохранить изменения";
      return;
    }
    playlistEditStore.closeEditor();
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

{#if editorVisible}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-[60] flex items-center justify-center p-6"
    style="background-color: color-mix(in srgb, var(--md-sys-color-scrim) 64%, transparent); backdrop-filter: blur(3px);"
    in:fade={{ duration: 160 }}
    out:fade={{ duration: 130 }}
    onclick={() => !saving && playlistEditStore.closeEditor()}
  >
    <div
      class="relative flex w-[min(92vw,680px)] max-h-[88vh] flex-col overflow-hidden rounded-[var(--md-sys-shape-dialog)] border shadow-2xl"
      style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
      in:m3Modal={{ duration: 220, startScale: 0.95, y: 12 }}
      out:m3Modal={{ duration: 150, startScale: 0.96, y: 8 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) =>
        dialogKeydown(e, editorEl, () => !saving && playlistEditStore.closeEditor())}
      bind:this={editorEl}
      role="dialog"
      aria-modal="true"
      aria-label={isCreate ? "Создать плейлист" : "Редактировать плейлист"}
      tabindex="-1"
    >
      <!-- Header -->
      <div class="flex shrink-0 items-center justify-between pl-6 pr-3 pt-3 pb-2">
        <h3
          class="text-base font-semibold tracking-tight"
          style="color: var(--md-sys-color-on-surface);"
        >
          {isCreate ? "Создать плейлист" : "Редактировать плейлист"}
        </h3>
        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
          style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);"
          onclick={() => playlistEditStore.closeEditor()}
          disabled={saving}
          title="Закрыть (Esc)"
          aria-label="Закрыть"
        >
          <Icon name="close" size={20} />
        </button>
      </div>

      <!-- Body -->
      <form onsubmit={submitEditor} class="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 pb-6 pt-2">
        <!-- Cover preview + actions -->
        <div class="mb-5 flex flex-col items-center">
          <div
            class="relative aspect-square h-48 w-48 overflow-hidden rounded-[var(--md-sys-shape-fab)] border shadow-md"
            style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
          >
            {#if pendingCoverPreviewUrl}
              <img
                src={pendingCoverPreviewUrl}
                alt="Обложка плейлиста"
                class="h-full w-full object-cover"
              />
            {:else if !isCreate && editedPlaylist && !coverCleared}
              <CoverArt
                coverUrl={editedPlaylist.coverUrl}
                coverUrls={editedPlaylist.coverUrls}
                alt={editedPlaylist.name}
                placeholderIcon="queue_music"
                placeholderSize={52}
                loading="eager"
              />
            {:else}
              <div
                class="flex h-full w-full items-center justify-center opacity-55"
                style="color: var(--md-sys-color-on-surface-variant);"
              >
                <Icon name="queue_music" size={52} />
              </div>
            {/if}
          </div>

          <div class="mt-3 flex items-center justify-center gap-2">
            <button
              type="button"
              class="inline-flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] px-3.5 text-sm font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
              style="color: var(--md-sys-color-on-surface);"
              onclick={handlePickCover}
              disabled={saving}
            >
              <Icon name="edit" size={18} />
              <span>Изменить</span>
            </button>

            <button
              type="button"
              class="inline-flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] px-3.5 text-sm font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={handleClearCover}
              disabled={saving || !hasRemovableCover}
            >
              <Icon name="delete" size={18} />
              <span>Убрать</span>
            </button>
          </div>
        </div>

        <!-- Name -->
        <div class="mb-4">
          <label
            for="playlist-editor-name"
            class="mb-1.5 block text-xs font-medium"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            Название
          </label>
          <input
            id="playlist-editor-name"
            bind:this={nameInput}
            bind:value={nameValue}
            type="text"
            maxlength="80"
            required
            placeholder="Введите название плейлиста"
            class="h-11 w-full rounded-[var(--md-sys-shape-search)] border px-4 text-sm outline-none transition-colors placeholder:text-[var(--md-sys-color-on-surface-variant)]"
            style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
          />
        </div>

        <!-- Description -->
        <div class="mb-5">
          <label
            for="playlist-editor-description"
            class="mb-1.5 block text-xs font-medium"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            Описание
          </label>
          <textarea
            id="playlist-editor-description"
            bind:value={descriptionValue}
            rows="3"
            maxlength="500"
            placeholder="Добавьте описание (необязательно)"
            class="w-full resize-none rounded-[var(--md-sys-shape-search)] border px-4 py-3 text-sm outline-none transition-colors placeholder:text-[var(--md-sys-color-on-surface-variant)]"
            style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
          ></textarea>
        </div>

        {#if formError}
          <p
            class="mb-4 rounded-[var(--md-sys-shape-button-small)] px-3 py-2 text-xs font-medium"
            style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
            role="alert"
          >
            {formError}
          </p>
        {/if}

        <!-- Footer buttons -->
        <div class="mt-auto flex items-center justify-end gap-2.5">
          <button
            type="button"
            class="h-10 rounded-[var(--md-sys-shape-button-small)] border px-5 text-sm font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
            style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
            onclick={() => playlistEditStore.closeEditor()}
            disabled={saving}
          >
            Отмена
          </button>
          <button
            type="submit"
            class="h-10 rounded-[var(--md-sys-shape-button-small)] px-5 text-sm font-semibold transition-transform hover:scale-[1.02] active:scale-95 disabled:opacity-40"
            style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
            disabled={!nameValue.trim() || saving}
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

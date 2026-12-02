<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { api } from "$lib/api/client";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { m3Popover } from "$lib/utils/motion";

  const playlist = $derived(
    playlistEditStore.playlistId === null
      ? null
      : libraryStore.playlists.find((p) => p.id === playlistEditStore.playlistId) ??
          null
  );

  let posStyle = $derived.by(() => {
    if (typeof window === "undefined") {
      return `left: ${playlistEditStore.anchorX}px; top: ${playlistEditStore.anchorY}px;`;
    }
    const width = 236;
    const height = 248;
    const left = Math.max(
      12,
      Math.min(playlistEditStore.anchorX, window.innerWidth - width - 12)
    );
    const top =
      playlistEditStore.anchorY + height > window.innerHeight - 12
        ? Math.max(12, playlistEditStore.anchorY - height - 44)
        : playlistEditStore.anchorY;
    return `left: ${left}px; top: ${top}px;`;
  });

  function handleRename() {
    if (!playlist) return;
    playlistEditStore.openRename(playlist.id);
  }

  async function handleChangeCover() {
    if (!playlist) return;
    const imagePath = await api.pickCoverImage();
    if (imagePath) {
      libraryStore.setPlaylistCover(playlist.id, imagePath);
    }
    playlistEditStore.close();
  }

  function handleClearCover() {
    if (!playlist) return;
    libraryStore.clearPlaylistCover(playlist.id);
    playlistEditStore.close();
  }

  function handleDelete() {
    if (!playlist) return;
    playlistEditStore.requestDelete(playlist.id);
  }

  async function handleExport() {
    if (!playlist) return;
    // id фиксируется ДО close(): playlist — derived от playlistEditStore,
    // после закрытия он становится null и обращение к .id падает.
    const playlistId = playlist.id;
    playlistEditStore.close();
    await libraryStore.exportPlaylist(playlistId);
  }
</script>

{#if playlistEditStore.isOpen && playlist}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50"
    in:fade={{ duration: 140 }}
    out:fade={{ duration: 120 }}
    onclick={() => playlistEditStore.close()}
  >
    <div
      class="fixed w-[236px] origin-top-right rounded-2xl border p-2 shadow-xl"
      style="{posStyle} background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      in:m3Popover={{ duration: 190, startScale: 0.93, y: -6 }}
      out:m3Popover={{ duration: 130, startScale: 0.96, y: -4 }}
      onclick={(e) => e.stopPropagation()}
      role="menu"
      aria-label="Управление плейлистом"
      tabindex="-1"
    >
      <p
        class="mb-1.5 truncate px-3 py-1.5 text-xs font-semibold"
        style="color: var(--md-sys-color-on-surface-variant);"
        title={playlist.name}
      >
        {playlist.name}
      </p>

      <button
        type="button"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-on-surface);"
        onclick={handleRename}
        role="menuitem"
      >
        <Icon name="edit" size={19} class="shrink-0 opacity-80" />
        Переименовать
      </button>

      <button
        type="button"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-on-surface);"
        onclick={handleChangeCover}
        role="menuitem"
      >
        <Icon name="photo_camera" size={19} class="shrink-0 opacity-80" />
        Изменить обложку
      </button>

      {#if playlist.customCoverUrl}
        <button
          type="button"
          class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
          style="color: var(--md-sys-color-on-surface);"
          onclick={handleClearCover}
          role="menuitem"
        >
          <Icon name="hide_image" size={19} class="shrink-0 opacity-80" />
          Убрать обложку
        </button>
      {/if}

      <button
        type="button"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-on-surface);"
        onclick={handleExport}
        role="menuitem"
      >
        <Icon name="file_download" size={19} class="shrink-0 opacity-80" />
        Экспорт в M3U8…
      </button>

      <button
        type="button"
        class="mt-1 flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-error);"
        onclick={handleDelete}
        role="menuitem"
      >
        <Icon name="delete" size={19} class="shrink-0 opacity-90" />
        Удалить плейлист
      </button>
    </div>
  </div>
{/if}

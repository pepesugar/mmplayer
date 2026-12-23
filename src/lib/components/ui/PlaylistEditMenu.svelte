<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { api } from "$lib/api/client";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { m3Popover } from "$lib/utils/motion";
  import { rovingKeynav } from "$lib/utils/focusA11y";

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
    const width = 224;
    // Высота по константам разметки (R6): 5-6 пунктов h-10 (40dp) + заголовок.
    const MENU_ITEM_H = 40;
    const height = MENU_ITEM_H * (playlist?.customCoverUrl ? 6 : 5) + 26;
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
    in:fade={{ duration: 120 }}
    out:fade={{ duration: 100 }}
    onclick={() => playlistEditStore.close()}
    oncontextmenu={(e) => {
      e.preventDefault();
      playlistEditStore.close();
    }}
  >
    <div
      class="fixed w-56 origin-top-right overflow-hidden rounded-[var(--md-sys-shape-menu)] border shadow-xl"
      style="{posStyle} background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
      in:m3Popover={{ duration: 170, startScale: 0.94, y: -5 }}
      out:m3Popover={{ duration: 110, startScale: 0.96, y: -4 }}
      onclick={(e) => e.stopPropagation()}
      oncontextmenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          playlistEditStore.close();
        }
      }}
      use:rovingKeynav={{
        selector: "[role=menuitem]",
        orientation: "vertical",
        focusOnMount: true,
      }}
      role="menu"
      aria-label="Управление плейлистом"
      tabindex="-1"
    >
      <p
        class="truncate px-3 pb-1 pt-1.5 text-[11px] font-semibold tracking-wide"
        style="color: var(--md-sys-color-on-surface-variant);"
        title={playlist.name}
      >
        {playlist.name}
      </p>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleRename}
      >
        <Icon name="edit" size={18} />
        <span>Переименовать</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleChangeCover}
      >
        <Icon name="image" size={18} />
        <span>Изменить обложку</span>
      </button>

      {#if playlist.customCoverUrl}
        <button
          type="button"
          role="menuitem"
          class="flex h-10 w-full items-center gap-2.5 px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          onclick={handleClearCover}
        >
          <Icon name="hide_image" size={18} />
          <span>Убрать обложку</span>
        </button>
      {/if}

      <div
        class="my-1 border-t"
        style="border-color: var(--md-sys-color-outline-variant);"
      ></div>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleExport}
      >
        <Icon name="file_download" size={18} />
        <span>Экспорт в M3U8…</span>
      </button>

      <div
        class="my-1 border-t"
        style="border-color: var(--md-sys-color-outline-variant);"
      ></div>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-error)_14%,transparent)]"
        style="color: var(--md-sys-color-error);"
        onclick={handleDelete}
      >
        <Icon name="delete" size={18} />
        <span>Удалить плейлист</span>
      </button>
    </div>
  </div>
{/if}

<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import {
    computePlaylistMenuPosition,
    estimatePlaylistMenuHeight,
    PLAYLIST_MENU_WIDTH,
    playlistMenuStore,
  } from "$lib/stores/playlistMenu.svelte";
  import { m3Popover } from "$lib/utils/motion";
  import { rovingKeynav, trapTab } from "$lib/utils/focusA11y";

  let newName = $state("");
  let feedback = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);
  let measuredHeight = $state<number>(0);

  // Фокус при открытии: rovingKeynav ставит фокус на первый пункт списка
  // плейлистов; если плейлистов нет — фокус уходит в поле ввода имени.
  $effect(() => {
    if (!playlistMenuStore.isOpen) {
      measuredHeight = 0;
      return;
    }
    if (dialogEl) {
      const hasRows = dialogEl.querySelector("[role=menuitem]");
      if (!hasRows) nameInput?.focus();
    }
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.stopPropagation();
      playlistMenuStore.close();
      return;
    }
    trapTab(event, dialogEl);
  }

  const isMiniPlayer = $derived(playlistMenuStore.placement === "miniplayer");
  const isReplace = $derived(playlistMenuStore.placement === "replace");

  const effectiveHeight = $derived(
    measuredHeight > 0
      ? measuredHeight
      : estimatePlaylistMenuHeight(libraryStore.playlists.length)
  );

  const computedPos = $derived.by(() => {
    if (isMiniPlayer) return null;
    if (typeof window === "undefined") {
      return {
        left: playlistMenuStore.anchorRect.left,
        top: playlistMenuStore.anchorRect.top,
        flippedUp: false,
      };
    }
    return computePlaylistMenuPosition(
      playlistMenuStore.placement === "replace" ? "replace" : "button",
      playlistMenuStore.anchorRect,
      window.innerWidth,
      window.innerHeight,
      effectiveHeight,
      PLAYLIST_MENU_WIDTH
    );
  });

  const posStyle = $derived(
    computedPos
      ? `left: ${computedPos.left}px; top: ${computedPos.top}px;`
      : ""
  );

  const originClass = $derived(
    isMiniPlayer
      ? "origin-bottom-right"
      : isReplace
        ? "origin-top-left"
        : computedPos?.flippedUp
          ? "origin-bottom-right"
          : "origin-top-right"
  );

  const motionInY = $derived(
    isMiniPlayer ? 10 : isReplace ? -4 : computedPos?.flippedUp ? 6 : -6
  );

  const motionOutY = $derived(
    isMiniPlayer ? 6 : isReplace ? -2 : computedPos?.flippedUp ? 4 : -4
  );

  function handleAdd(playlistId: string) {
    if (playlistMenuStore.trackId === null) return;
    const added = libraryStore.addTrackToPlaylist(playlistId, playlistMenuStore.trackId);
    feedback = added ? "Трек добавлен" : "Уже в плейлисте";
    setTimeout(() => {
      feedback = null;
      playlistMenuStore.close();
    }, 550);
  }

  function handleCreate(event: Event) {
    event.preventDefault();
    if (playlistMenuStore.trackId === null) return;
    const created = libraryStore.createPlaylist(newName, playlistMenuStore.trackId);
    if (created) {
      newName = "";
      playlistMenuStore.close();
    }
  }
</script>

{#if playlistMenuStore.isOpen && playlistMenuStore.trackId !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50"
    in:fade={{ duration: 140 }}
    out:fade={{ duration: 120 }}
    onclick={() => playlistMenuStore.close()}
  >
    <div
      class="fixed w-[288px] overflow-hidden rounded-[var(--md-sys-shape-dialog)] border shadow-2xl {originClass} {isMiniPlayer
        ? 'bottom-22 right-4'
        : ''}"
      style="{posStyle} background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      in:m3Popover={{ duration: 190, startScale: 0.94, y: motionInY }}
      out:m3Popover={{ duration: 130, startScale: 0.96, y: motionOutY }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
      use:rovingKeynav={{
        selector: "[role=menuitem]",
        orientation: "vertical",
        focusOnMount: true,
      }}
      bind:this={dialogEl}
      bind:offsetHeight={measuredHeight}
      role="menu"
      aria-label="Добавить в плейлист"
      tabindex="-1"
    >
      <!-- Header -->
      <div
        class="flex items-center justify-between gap-1 pb-2 pr-3 pt-3 {playlistMenuStore.canGoBack
          ? 'pl-2'
          : 'pl-5'}"
      >
        <div class="flex min-w-0 items-center gap-1">
          {#if playlistMenuStore.canGoBack}
            <button
              type="button"
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] bg-transparent transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="color: var(--md-sys-color-on-surface);"
              onclick={() => playlistMenuStore.goBack()}
              title="Назад"
              aria-label="Назад к меню трека"
            >
              <Icon name="arrow_back" size={19} />
            </button>
          {/if}
          <span
            class="truncate text-sm font-semibold"
            style="color: var(--md-sys-color-on-surface);"
          >
            Добавить в плейлист
          </span>
        </div>
        <button
          type="button"
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          style="background-color: var(--md-sys-color-surface-container-highest); color: var(--md-sys-color-on-surface);"
          onclick={() => playlistMenuStore.close()}
          aria-label="Закрыть"
        >
          <Icon name="close" size={20} />
        </button>
      </div>

      {#if feedback}
        <div
          class="mx-4 mb-2 rounded-[var(--md-sys-shape-button-small)] px-3 py-2 text-xs font-medium"
          style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
          transition:fade={{ duration: 140 }}
        >
          {feedback}
        </div>
      {/if}

      <!-- Playlists List -->
      <div class="max-h-56 overflow-y-auto px-2 py-1">
        {#each libraryStore.playlists as playlist (playlist.id)}
          {@const alreadyIn = playlist.trackIds.includes(playlistMenuStore.trackId)}
          <button
            type="button"
            role="menuitem"
            class="flex h-10 w-full items-center justify-between gap-2 rounded-[var(--md-sys-shape-card)] px-3 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: var(--md-sys-color-on-surface);"
            onclick={() => handleAdd(playlist.id)}
          >
            <span class="truncate">{playlist.name}</span>
            {#if alreadyIn}
              <Icon
                name="check"
                size={18}
                class="shrink-0"
              />
            {:else}
              <Icon name="add" size={18} class="shrink-0 opacity-70" />
            {/if}
          </button>
        {:else}
          <p
            class="px-3 py-2 text-xs"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            Плейлистов пока нет
          </p>
        {/each}
      </div>

      <!-- Create New Playlist Footer -->
      <form
        class="mt-1 flex items-center gap-2 border-t px-4 py-3"
        style="border-color: var(--md-sys-color-outline-variant);"
        onsubmit={handleCreate}
      >
        <input
          type="text"
          bind:value={newName}
          bind:this={nameInput}
          placeholder="Название плейлиста..."
          class="h-10 min-w-0 flex-1 rounded-[var(--md-sys-shape-search)] border px-3 text-xs outline-none"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
        />
        <button
          type="submit"
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-transform hover:scale-[1.03] active:scale-95 disabled:opacity-40"
          style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
          disabled={!newName.trim()}
          aria-label="Создать плейлист"
        >
          <Icon name="add" size={18} />
        </button>
      </form>
    </div>
  </div>
{/if}

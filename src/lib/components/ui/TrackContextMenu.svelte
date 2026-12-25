<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import {
    computeTrackMenuPosition,
    trackMenuStore,
  } from "$lib/stores/trackMenu.svelte";
  import { m3Popover } from "$lib/utils/motion";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  const req = $derived(trackMenuStore.request);
  let menuEl = $state<HTMLDivElement | null>(null);
  const track = $derived(
    req ? (libraryStore.getTrackById(req.track.id) ?? req.track) : null
  );
  const hasRemoveFromPlaylist = $derived(Boolean(req?.playlistId));

  const posStyle = $derived.by(() => {
    if (!trackMenuStore.isOpen) return "";
    if (typeof window === "undefined") {
      return `left: ${trackMenuStore.anchorX}px; top: ${trackMenuStore.anchorY}px;`;
    }
    const { left, top } = computeTrackMenuPosition(
      trackMenuStore.anchorX,
      trackMenuStore.anchorY,
      window.innerWidth,
      window.innerHeight,
      trackMenuStore.align,
      hasRemoveFromPlaylist
    );
    return `left: ${left}px; top: ${top}px;`;
  });

  function handlePlay() {
    if (!req || !track) return;
    if (req.onPlay) {
      req.onPlay();
    } else {
      const list = req.tracks && req.tracks.length > 0 ? req.tracks : [track];
      const idx = req.index ?? 0;
      playerStore.playTracks(list, idx);
    }
    trackMenuStore.close();
  }

  function handleEnqueue() {
    if (!track) return;
    playerStore.enqueueTrack(track);
    trackMenuStore.close();
  }

  function handleOpenArtist() {
    if (!track) return;
    if (playerStore.queueOpen) playerStore.closeQueue();
    if (playerStore.fullscreenOpen) playerStore.closeFullscreen();
    modalStore.openArtist(track.artistId, "tracks");
    trackMenuStore.close();
  }

  function handleOpenAlbum() {
    if (!track) return;
    if (playerStore.queueOpen) playerStore.closeQueue();
    if (playerStore.fullscreenOpen) playerStore.closeFullscreen();
    modalStore.openRelease(String(track.albumId), "album");
    trackMenuStore.close();
  }

  function handleOpenProperties() {
    if (!track) return;
    const trackId = track.id;
    trackMenuStore.close();
    modalStore.openTrackInfo(trackId);
  }

  function handleAddToPlaylist() {
    if (!track || !req) return;
    const trackId = track.id;
    const rect = menuEl?.getBoundingClientRect();
    const left = rect ? rect.left : trackMenuStore.anchorX;
    const top = rect ? rect.top : trackMenuStore.anchorY;
    const snapshot = {
      request: req,
      anchorX: trackMenuStore.anchorX,
      anchorY: trackMenuStore.anchorY,
      align: trackMenuStore.align,
    };
    trackMenuStore.close();
    playlistMenuStore.openReplacingMenu(trackId, left, top, () => {
      trackMenuStore.reopen(snapshot);
    });
  }

  function handleToggleFavorite() {
    if (!track) return;
    libraryStore.toggleTrackFavorite(track.id);
    trackMenuStore.close();
  }

  function handleRemoveFromPlaylist() {
    if (!track || !req?.playlistId) return;
    libraryStore.removeTrackFromPlaylist(req.playlistId, track.id);
    trackMenuStore.close();
  }
</script>

{#if trackMenuStore.isOpen && track}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50"
    in:fade={{ duration: 120 }}
    out:fade={{ duration: 100 }}
    onclick={() => trackMenuStore.close()}
    oncontextmenu={(e) => {
      e.preventDefault();
      trackMenuStore.close();
    }}
  >
    <div
      bind:this={menuEl}
      class="fixed w-56 overflow-hidden rounded-[var(--md-sys-shape-menu)] border shadow-xl"
      class:origin-top-right={trackMenuStore.align === "button"}
      class:origin-top-left={trackMenuStore.align === "cursor"}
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
          trackMenuStore.close();
        }
      }}
      use:rovingKeynav={{
        selector: "[role=menuitem]",
        orientation: "vertical",
        focusOnMount: true,
      }}
      role="menu"
      aria-label="Действия с треком"
      tabindex="-1"
    >
      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handlePlay}
      >
        <Icon name="play_arrow" filled size={18} class="shrink-0" />
        <span class="truncate">Воспроизвести</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleEnqueue}
      >
        <Icon name="queue_music" size={18} class="shrink-0" />
        <span class="truncate">Добавить в очередь</span>
      </button>

      <div
        class="my-1 border-t"
        style="border-color: var(--md-sys-color-outline-variant);"
      ></div>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleOpenArtist}
      >
        <Icon name="person" size={18} class="shrink-0" />
        <span class="truncate">Перейти к исполнителю</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleOpenAlbum}
      >
        <Icon name="album" size={18} class="shrink-0" />
        <span class="truncate">Перейти к альбому</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleOpenProperties}
      >
        <Icon name="info" size={18} class="shrink-0" />
        <span class="truncate">Свойства файла</span>
      </button>

      <div
        class="my-1 border-t"
        style="border-color: var(--md-sys-color-outline-variant);"
      ></div>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleAddToPlaylist}
      >
        <Icon name="playlist_add" size={18} class="shrink-0" />
        <span class="truncate">Добавить в плейлист</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        onclick={handleToggleFavorite}
      >
        <Icon name="favorite" filled={track.isFavorite} size={18} class="shrink-0" />
        <span class="truncate">
          {track.isFavorite ? "Убрать из избранного" : "В избранное"}
        </span>
      </button>

      {#if hasRemoveFromPlaylist}
        <div
          class="my-1 border-t"
          style="border-color: var(--md-sys-color-outline-variant);"
        ></div>

        <button
          type="button"
          role="menuitem"
          class="flex h-10 w-full items-center gap-2.5 px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-error)_14%,transparent)]"
          style="color: var(--md-sys-color-error);"
          onclick={handleRemoveFromPlaylist}
        >
          <Icon name="delete" size={18} class="shrink-0" />
          <span class="truncate">Удалить из плейлиста</span>
        </button>
      {/if}
    </div>
  </div>
{/if}

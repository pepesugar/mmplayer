<script lang="ts">
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { createVirtualizer } from "@tanstack/svelte-virtual";
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import ViewModeMenu from "$lib/components/ui/ViewModeMenu.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import type { Track, TrackSortField } from "$lib/types";
  import { formatDuration } from "$lib/utils/format";
  import { m3Popover } from "$lib/utils/motion";
  import {
    resolveVirtualTrackRows,
    shouldResetScrollTop,
    TRACK_ROW_HEIGHT,
  } from "$lib/utils/virtualTracks";

  let scrollEl = $state<HTMLDivElement | null>(null);
  let actionMenu = $state<{
    track: Track;
    index: number;
    anchorX: number;
    anchorY: number;
  } | null>(null);

  const tracks = $derived(libraryStore.filteredTracks);

  const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
    count: 0,
    getScrollElement: () => scrollEl,
    estimateSize: () => TRACK_ROW_HEIGHT,
    overscan: 8,
  });

  $effect(() => {
    const el = scrollEl;
    const count = tracks.length;
    if (el && shouldResetScrollTop(el.scrollTop, count, TRACK_ROW_HEIGHT)) {
      el.scrollTop = 0;
    }
    untrack(() => {
      $virtualizer.setOptions({
        count,
        getScrollElement: () => el,
      });
    });
  });

  const visibleRows = $derived(
    resolveVirtualTrackRows($virtualizer.getVirtualItems(), tracks)
  );

  const sortColumns: Array<{
    field: TrackSortField;
    label: string;
    class: string;
  }> = [
    { field: "title", label: "Название", class: "min-w-0" },
    { field: "artistName", label: "Исполнитель", class: "min-w-0" },
    { field: "albumTitle", label: "Альбом", class: "min-w-0" },
    { field: "genre", label: "Жанр", class: "min-w-0" },
    { field: "year", label: "Год", class: "min-w-0" },
    {
      field: "durationMs",
      label: "Длительность",
      class: "min-w-0 justify-center text-center",
    },
  ];

  const actionMenuPosStyle = $derived.by(() => {
    if (!actionMenu) return "";
    if (typeof window === "undefined") {
      return `left: ${actionMenu.anchorX}px; top: ${actionMenu.anchorY}px;`;
    }
    const width = 224;
    const height = 256;
    const left = Math.max(
      12,
      Math.min(actionMenu.anchorX - width + 32, window.innerWidth - width - 12)
    );
    const top =
      actionMenu.anchorY + height > window.innerHeight - 12
        ? Math.max(12, actionMenu.anchorY - height - 40)
        : actionMenu.anchorY;
    return `left: ${left}px; top: ${top}px;`;
  });

  function sortIcon(field: TrackSortField): string | null {
    if (libraryStore.trackSortField !== field) return null;
    return libraryStore.trackSortDir === "asc" ? "arrow_upward" : "arrow_downward";
  }

  function openActionMenu(track: Track, index: number, event: MouseEvent) {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement | null)?.getBoundingClientRect();
    actionMenu = {
      track,
      index,
      anchorX: rect ? rect.left : event.clientX,
      anchorY: rect ? rect.bottom + 6 : event.clientY + 6,
    };
  }

  function closeActionMenu() {
    actionMenu = null;
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && actionMenu) {
      closeActionMenu();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="flex h-full flex-col overflow-hidden">
  <!-- Section Header -->
  <div
    class="flex shrink-0 items-center justify-between border-b px-6 py-3.5"
    style="border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="flex items-baseline gap-2.5">
      <h1 class="text-xl font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
        Треки
      </h1>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {tracks.length}
      </span>
    </div>

    <ViewModeMenu
      value={libraryStore.tracksViewMode}
      onChange={(mode) => (libraryStore.tracksViewMode = mode)}
    />
  </div>

  {#if tracks.length === 0}
    <div class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <Icon name="music_off" size={44} class="mb-3 opacity-50" />
      <p class="text-base font-medium">Треки не найдены</p>
      <p class="mt-1 text-sm" style="color: var(--md-sys-color-on-surface-variant);">
        Добавьте папку с музыкой в настройках или очистите поиск
      </p>
    </div>
  {:else if libraryStore.tracksViewMode === "list"}
    <!-- Sticky Table Header -->
    <div
      class="grid shrink-0 grid-cols-[44px_minmax(140px,2.1fr)_minmax(100px,1.3fr)_minmax(100px,1.4fr)_minmax(72px,0.85fr)_56px_104px_104px] items-center gap-3 border-b py-2.5 pl-6 pr-[31px] text-xs font-medium"
      style="background-color: var(--md-sys-color-surface); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface-variant);"
    >
      <span class="text-center">№</span>
      {#each sortColumns as col (col.field)}
        <button
          type="button"
          class="flex items-center gap-1 truncate text-left transition-colors hover:text-[var(--md-sys-color-on-surface)] {col.class}"
          onclick={() => libraryStore.toggleTrackSort(col.field)}
        >
          <span class="truncate">{col.label}</span>
          {#if sortIcon(col.field)}
            <Icon name={sortIcon(col.field)!} size={14} class="shrink-0" />
          {/if}
        </button>
      {/each}
      <span class="sr-only">Действия</span>
    </div>

    <!-- Virtualized Table Body -->
    <div
      bind:this={scrollEl}
      class="min-h-0 flex-1 overflow-y-scroll px-4 py-1.5"
    >
      <div class="relative w-full" style="height: {$virtualizer.getTotalSize()}px;">
        {#each visibleRows as { vRow, track } (track.id)}
          {@const isActive = playerStore.currentTrackId === track.id}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group absolute left-0 top-0 grid w-full cursor-pointer grid-cols-[44px_minmax(140px,2.1fr)_minmax(100px,1.3fr)_minmax(100px,1.4fr)_minmax(72px,0.85fr)_56px_104px_104px] items-center gap-3 rounded-xl px-2 transition-colors"
            style="height: {vRow.size}px; transform: translateY({vRow.start}px); background-color: {isActive
              ? 'var(--md-sys-color-primary-container)'
              : 'transparent'}; color: {isActive
              ? 'var(--md-sys-color-on-primary-container)'
              : 'var(--md-sys-color-on-surface)'};"
            class:hover:bg-[var(--md-sys-color-surface-container-high)]={!isActive}
            onclick={() => playerStore.playTracks(tracks, vRow.index)}
          >
            <!-- Index / Play icon -->
            <div class="flex items-center justify-center">
              {#if isActive && playerStore.isPlaying}
                <Icon name="graphic_eq" size={18} />
              {:else}
                <span class="tabular-nums text-xs opacity-70 group-hover:hidden">
                  {vRow.index + 1}.
                </span>
                <Icon name="play_arrow" filled size={20} class="hidden group-hover:inline-flex" />
              {/if}
            </div>

            <!-- Title -->
            <div class="truncate text-sm font-medium" title={track.title}>
              {track.title}
            </div>

            <!-- Artist (opens Artist Modal 09) -->
            <div class="min-w-0">
              <button
                type="button"
                class="block max-w-full truncate text-left text-sm opacity-85 hover:underline"
                onclick={(e) => {
                  e.stopPropagation();
                  modalStore.openArtist(track.artistId, "tracks");
                }}
                title={track.artistName}
              >
                {track.artistName}
              </button>
            </div>

            <!-- Album (opens Release Modal 08) -->
            <div class="min-w-0">
              <button
                type="button"
                class="block max-w-full truncate text-left text-sm opacity-85 hover:underline"
                onclick={(e) => {
                  e.stopPropagation();
                  modalStore.openRelease(String(track.albumId), "album");
                }}
                title={track.albumTitle}
              >
                {track.albumTitle}
              </button>
            </div>

            <!-- Genre -->
            <div class="truncate text-xs opacity-75" title={track.genre}>
              {track.genre}
            </div>

            <!-- Year -->
            <div class="tabular-nums text-xs opacity-75">
              {track.year ?? "—"}
            </div>

            <!-- Duration -->
            <div class="tabular-nums text-center text-xs opacity-80">
              {formatDuration(track.durationMs)}
            </div>

            <!-- Actions: Favorite + Add to Playlist + More -->
            <div class="flex items-center justify-end gap-1">
              <button
                type="button"
                class="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10"
                style="color: {track.isFavorite
                  ? isActive
                    ? 'var(--md-sys-color-on-primary-container)'
                    : 'var(--md-sys-color-primary)'
                  : 'inherit'};"
                onclick={(e) => {
                  e.stopPropagation();
                  libraryStore.toggleTrackFavorite(track.id);
                }}
                title="Избранное"
                aria-label="Избранное"
              >
                <Icon name="favorite" filled={track.isFavorite} size={18} />
              </button>

              <button
                type="button"
                class="flex h-8 w-8 items-center justify-center rounded-full opacity-80 transition-colors hover:bg-white/10 hover:opacity-100"
                onclick={(e) => {
                  e.stopPropagation();
                  playlistMenuStore.open(track.id, e);
                }}
                title="Добавить в плейлист"
                aria-label="Добавить в плейлист"
              >
                <Icon name="add" size={19} />
              </button>

              <button
                type="button"
                class="flex h-8 w-8 items-center justify-center rounded-full opacity-80 transition-colors hover:bg-white/10 hover:opacity-100"
                onclick={(e) => openActionMenu(track, vRow.index, e)}
                title="Ещё"
                aria-label="Действия с треком"
              >
                <Icon name="more_horiz" size={19} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {:else}
    <!-- Grid View (Карточки) -->
    <div class="flex-1 overflow-y-auto px-6 py-5">
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each tracks as track, idx (track.id)}
          <MediaCard
            title={track.title}
            subtitle={track.artistName}
            coverUrl={track.albumCoverUrl}
            placeholderIcon="music_note"
            onOpen={() => playerStore.playTracks(tracks, idx)}
            onPlay={() => playerStore.playTracks(tracks, idx)}
            onSubtitleClick={() => modalStore.openArtist(track.artistId, "tracks")}
          />
        {/each}
      </div>
    </div>
  {/if}
</div>

{#if actionMenu}
  {@const menu = actionMenu}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50"
    in:fade={{ duration: 120 }}
    out:fade={{ duration: 100 }}
    onclick={closeActionMenu}
  >
    <div
      class="fixed w-56 origin-top-right rounded-2xl border p-1.5 shadow-xl"
      style="{actionMenuPosStyle} background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
      in:m3Popover={{ duration: 180, startScale: 0.94, y: -6 }}
      out:m3Popover={{ duration: 120, startScale: 0.96, y: -4 }}
      onclick={(e) => e.stopPropagation()}
      role="menu"
      aria-label="Действия с треком"
      tabindex="-1"
    >
      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={() => {
          playerStore.playTracks(tracks, menu.index);
          closeActionMenu();
        }}
      >
        <Icon name="play_arrow" filled size={18} />
        <span>Воспроизвести</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={() => {
          playerStore.enqueueTrack(menu.track);
          closeActionMenu();
        }}
      >
        <Icon name="queue_music" size={18} />
        <span>Добавить в очередь</span>
      </button>

      <div class="my-1 border-t" style="border-color: var(--md-sys-color-outline-variant);"></div>

      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={() => {
          modalStore.openArtist(menu.track.artistId, "tracks");
          closeActionMenu();
        }}
      >
        <Icon name="person" size={18} />
        <span>Перейти к исполнителю</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={() => {
          modalStore.openRelease(String(menu.track.albumId), "album");
          closeActionMenu();
        }}
      >
        <Icon name="album" size={18} />
        <span>Перейти к альбому</span>
      </button>

      <div class="my-1 border-t" style="border-color: var(--md-sys-color-outline-variant);"></div>

      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={(e) => {
          const trackId = menu.track.id;
          closeActionMenu();
          playlistMenuStore.open(trackId, e);
        }}
      >
        <Icon name="playlist_add" size={18} />
        <span>Добавить в плейлист</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-sm transition-colors hover:bg-white/8"
        onclick={() => {
          libraryStore.toggleTrackFavorite(menu.track.id);
          closeActionMenu();
        }}
      >
        <Icon name="favorite" filled={menu.track.isFavorite} size={18} />
        <span>{menu.track.isFavorite ? "Убрать из избранного" : "В избранное"}</span>
      </button>
    </div>
  </div>
{/if}

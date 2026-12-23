<script lang="ts">
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { createVirtualizer } from "@tanstack/svelte-virtual";
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import ViewModeMenu from "$lib/components/ui/ViewModeMenu.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { trackMenuStore } from "$lib/stores/trackMenu.svelte";
  import type { Track, TrackSortField } from "$lib/types";
  import { formatDuration } from "$lib/utils/format";
  import { titleMarquee } from "$lib/utils/titleOverflow";
  import { m3Popover } from "$lib/utils/motion";
  import {
    computeCenteredScrollTop,
    computeJumpToCurrentDirection,
    resolveVirtualTrackRows,
    shouldResetScrollTop,
    TRACK_ROW_HEIGHT,
    type JumpDirection,
  } from "$lib/utils/virtualTracks";
  import { WindowedList } from "$lib/utils/windowedList.svelte";

  const LIST_PADDING_TOP = 6;

  let scrollEl = $state<HTMLDivElement | null>(null);
  let gridScrollEl = $state<HTMLDivElement | null>(null);
  let listScrollTop = $state(0);
  let listViewportHeight = $state(0);
  let gridJumpDirection = $state<JumpDirection>(null);

  const gridWindow = new WindowedList();

  const tracks = $derived(libraryStore.filteredTracks);

  const currentTrackIndex = $derived.by(() => {
    const activeId = playerStore.currentTrackId;
    if (activeId === null) return -1;
    return tracks.findIndex((t) => t.id === activeId);
  });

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
      listScrollTop = 0;
    }
    untrack(() => {
      $virtualizer.setOptions({
        count,
        getScrollElement: () => el,
      });
    });
  });

  $effect(() => {
    const el = scrollEl;
    if (!el) {
      listViewportHeight = 0;
      return;
    }
    const syncMetrics = () => {
      listScrollTop = el.scrollTop;
      listViewportHeight = el.clientHeight;
    };
    syncMetrics();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(syncMetrics);
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    // При смене набора треков окно рендера сетки сбрасывается.
    void tracks.length;
    gridWindow.reset(tracks.length);
  });

  function updateGridJumpDirection() {
    const el = gridScrollEl;
    const activeId = playerStore.currentTrackId;
    if (!el || activeId === null || currentTrackIndex < 0) {
      gridJumpDirection = null;
      return;
    }
    const card = el.querySelector<HTMLElement>(`[data-track-card-id="${activeId}"]`);
    if (!card) {
      gridJumpDirection = null;
      return;
    }
    const containerRect = el.getBoundingClientRect();
    const cardRect = card.getBoundingClientRect();
    if (cardRect.bottom <= containerRect.top) {
      gridJumpDirection = "up";
    } else if (cardRect.top >= containerRect.bottom) {
      gridJumpDirection = "down";
    } else {
      gridJumpDirection = null;
    }
  }

  $effect(() => {
    const el = gridScrollEl;
    // Re-evaluate whenever active track, tracks list, or view mode changes
    void playerStore.currentTrackId;
    void tracks.length;
    if (!el || libraryStore.tracksViewMode !== "grid") {
      gridJumpDirection = null;
      return;
    }
    updateGridJumpDirection();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(updateGridJumpDirection);
    observer.observe(el);
    return () => observer.disconnect();
  });

  const listJumpDirection = $derived<JumpDirection>(
    computeJumpToCurrentDirection(
      currentTrackIndex,
      listScrollTop,
      listViewportHeight,
      TRACK_ROW_HEIGHT,
      LIST_PADDING_TOP
    )
  );

  const jumpDirection = $derived<JumpDirection>(
    libraryStore.tracksViewMode === "list" ? listJumpDirection : gridJumpDirection
  );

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

  function sortIcon(field: TrackSortField): string | null {
    if (libraryStore.trackSortField !== field) return null;
    return libraryStore.trackSortDir === "asc" ? "arrow_upward" : "arrow_downward";
  }

  function handleListScroll(event: Event) {
    const el = event.currentTarget as HTMLDivElement;
    listScrollTop = el.scrollTop;
    listViewportHeight = el.clientHeight;
  }

  function scrollToCurrentTrack() {
    if (currentTrackIndex < 0) return;
    if (libraryStore.tracksViewMode === "list" && scrollEl) {
      const targetTop = computeCenteredScrollTop(
        currentTrackIndex,
        scrollEl.clientHeight,
        TRACK_ROW_HEIGHT,
        LIST_PADDING_TOP
      );
      scrollEl.scrollTo({ top: targetTop, behavior: "smooth" });
      return;
    }
    const activeId = playerStore.currentTrackId;
    if (gridScrollEl && activeId !== null) {
      const card = gridScrollEl.querySelector<HTMLElement>(
        `[data-track-card-id="${activeId}"]`
      );
      card?.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }

  function openTrackMenuFromButton(track: Track, index: number, event: MouseEvent) {
    trackMenuStore.openFromButton({ track, tracks, index }, event);
  }

  function openTrackMenuAtCursor(track: Track, index: number, event: MouseEvent) {
    trackMenuStore.openAtCursor({ track, tracks, index }, event);
  }
</script>

<div class="relative flex h-full flex-col overflow-hidden">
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
          aria-label="Сортировка: {col.label}"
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
      onscroll={handleListScroll}
      class="min-h-0 flex-1 overflow-y-scroll px-4 py-1.5"
    >
      <div class="relative w-full" style="height: {$virtualizer.getTotalSize()}px;">
        {#each visibleRows as { vRow, track } (track.id)}
          {@const isActive = playerStore.currentTrackId === track.id}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group absolute left-0 top-0 grid w-full cursor-pointer grid-cols-[44px_minmax(140px,2.1fr)_minmax(100px,1.3fr)_minmax(100px,1.4fr)_minmax(72px,0.85fr)_56px_104px_104px] items-center gap-3 rounded-[var(--md-sys-shape-card)] px-2 transition-colors"
            style="height: {vRow.size}px; transform: translateY({vRow.start}px); background-color: {isActive
              ? 'var(--md-sys-color-primary-container)'
              : 'transparent'}; color: {isActive
              ? 'var(--md-sys-color-on-primary-container)'
              : 'var(--md-sys-color-on-surface)'};"
            class:hover:bg-[var(--md-sys-color-surface-container-high)]={!isActive}
            tabindex="0"
            role="button"
            aria-label="Воспроизвести {track.title}"
            onclick={() => playerStore.playTracks(tracks, vRow.index)}
            onkeydown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                playerStore.playTracks(tracks, vRow.index);
              }
            }}
            oncontextmenu={(e) => openTrackMenuAtCursor(track, vRow.index, e)}
          >
            <!-- Index / Play icon -->
            <div class="flex items-center justify-center">
              {#if isActive && playerStore.isPlaying}
                <Icon name="graphic_eq" size={18} />
              {:else}
                <span class="tabular-nums text-xs text-[color:var(--md-sys-color-on-surface-variant)] group-hover:hidden">
                  {vRow.index + 1}.
                </span>
                <Icon name="play_arrow" filled size={20} class="hidden group-hover:inline-flex" />
              {/if}
            </div>

            <!-- Title -->
            <div class="min-w-0 overflow-hidden whitespace-nowrap" use:titleMarquee title={track.title}>
              <span class="title-marquee text-sm font-medium">{track.title}</span>
            </div>

            <!-- Artist (opens Artist Modal 09) -->
            <div class="min-w-0">
              <ArtistLinks
                artists={track.artists}
                fallback={track.artistName}
                onSelect={(artist) => {
                  modalStore.openArtist(artist.id, "tracks");
                }}
                class="max-w-full text-sm"
              />
            </div>

            <!-- Album (opens Release Modal 08) -->
            <div class="min-w-0">
              <button
                type="button"
                class="block max-w-full truncate text-left text-sm hover:underline"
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
            <div class="truncate text-xs text-[color:var(--md-sys-color-on-surface-variant)]" title={track.genre}>
              {track.genre}
            </div>

            <!-- Year -->
            <div class="tabular-nums text-xs text-[color:var(--md-sys-color-on-surface-variant)]">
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
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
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
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-80 transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] hover:opacity-100"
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
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-80 transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] hover:opacity-100"
                onclick={(e) => openTrackMenuFromButton(track, vRow.index, e)}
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
    <div
      bind:this={gridScrollEl}
      onscroll={() => {
        updateGridJumpDirection();
        gridWindow.maybeExpand(gridScrollEl, tracks.length);
      }}
      class="flex-1 overflow-y-auto px-6 py-5"
    >
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each gridWindow.visible(tracks) as track, idx (track.id)}
          <div data-track-card-id={track.id}>
            <MediaCard
              title={track.title}
              subtitle={track.artistName}
              subtitleArtists={track.artists}
              coverUrl={track.albumCoverUrl}
              placeholderIcon="music_note"
              onOpen={() => playerStore.playTracks(tracks, idx)}
              onPlay={() => playerStore.playTracks(tracks, idx)}
              onSubtitleArtistClick={(artist) => modalStore.openArtist(artist.id, "tracks")}
              onContextMenu={(e) => openTrackMenuAtCursor(track, idx, e)}
            />
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if jumpDirection}
    <button
      type="button"
      class="absolute bottom-5 right-6 z-20 flex items-center gap-2 rounded-[var(--md-sys-shape-fab)] border px-4 py-2.5 text-sm font-medium shadow-xl transition-transform hover:scale-[1.02] active:scale-95"
      style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); border-color: color-mix(in srgb, var(--md-sys-color-primary) 32%, var(--md-sys-color-outline-variant));"
      in:m3Popover={{ duration: 180, startScale: 0.92, y: 8 }}
      out:fade={{ duration: 130 }}
      onclick={scrollToCurrentTrack}
      title="Перейти к текущему треку"
      aria-label="Перейти к текущему треку"
    >
      <span>Перейти к текущ.</span>
      <Icon
        name={jumpDirection === "up" ? "arrow_upward" : "arrow_downward"}
        size={18}
      />
    </button>
  {/if}
</div>

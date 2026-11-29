<script lang="ts">
  import { createVirtualizer } from "@tanstack/svelte-virtual";
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import ViewModeMenu from "$lib/components/ui/ViewModeMenu.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import type { TrackSortField } from "$lib/types";
  import { formatDuration } from "$lib/utils/format";

  let scrollEl = $state<HTMLDivElement | null>(null);

  const tracks = $derived(libraryStore.filteredTracks);

  const virtualizer = $derived(
    createVirtualizer<HTMLDivElement, HTMLDivElement>({
      count: tracks.length,
      getScrollElement: () => scrollEl,
      estimateSize: () => 52,
      overscan: 8,
    })
  );

  const sortColumns: Array<{ field: TrackSortField; label: string; class: string }> = [
    { field: "title", label: "Название", class: "min-w-0" },
    { field: "artistName", label: "Исполнитель", class: "min-w-0" },
    { field: "albumTitle", label: "Альбом", class: "min-w-0" },
    { field: "genre", label: "Жанр", class: "min-w-0" },
    { field: "year", label: "Год", class: "w-16" },
  ];

  function sortIcon(field: TrackSortField): string | null {
    if (libraryStore.trackSortField !== field) return null;
    return libraryStore.trackSortDir === "asc" ? "arrow_upward" : "arrow_downward";
  }
</script>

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
      class="grid shrink-0 grid-cols-[44px_minmax(180px,2.2fr)_minmax(130px,1.3fr)_minmax(140px,1.4fr)_minmax(90px,0.9fr)_64px_124px] items-center gap-3 border-b px-6 py-2.5 text-xs font-medium"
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
            <Icon name={sortIcon(col.field)!} size={14} />
          {/if}
        </button>
      {/each}
      <span class="text-right">Время</span>
    </div>

    <!-- Virtualized Table Body -->
    <div bind:this={scrollEl} class="flex-1 overflow-y-auto px-4 py-1.5">
      <div class="relative w-full" style="height: {$virtualizer.getTotalSize()}px;">
        {#each $virtualizer.getVirtualItems() as vRow (tracks[vRow.index].id)}
          {@const track = tracks[vRow.index]}
          {@const isActive = playerStore.currentTrackId === track.id}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group absolute left-0 top-0 grid w-full cursor-pointer grid-cols-[44px_minmax(180px,2.2fr)_minmax(130px,1.3fr)_minmax(140px,1.4fr)_minmax(90px,0.9fr)_64px_124px] items-center gap-3 rounded-xl px-2 transition-colors"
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

            <!-- Actions + Duration -->
            <div class="flex items-center justify-end gap-1.5">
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

              <span class="tabular-nums w-11 text-right text-xs opacity-80">
                {formatDuration(track.durationMs)}
              </span>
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

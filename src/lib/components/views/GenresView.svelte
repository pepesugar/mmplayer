<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { pluralize } from "$lib/utils/format";

  const genres = $derived(libraryStore.genreEntries);

  function playGenre(genre: string, shuffle: boolean) {
    const tracks = libraryStore.getGenreTracks(genre);
    if (tracks.length > 0) {
      playerStore.playTracks(tracks, 0, { shuffle });
    }
  }

  function openGenre(genre: string) {
    modalStore.openRelease(genre, "genre");
  }
</script>

<div class="flex h-full flex-col overflow-hidden">
  <!-- Header -->
  <div
    class="flex shrink-0 items-center justify-between border-b px-6 py-3.5"
    style="border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="flex items-baseline gap-2.5">
      <h1 class="text-xl font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
        Жанры
      </h1>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {genres.length}
      </span>
    </div>
  </div>

  {#if genres.length === 0}
    <div class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <Icon name="category" size={44} class="mb-3 opacity-50" />
      <p class="text-base font-medium">Жанров пока нет</p>
      <p class="mt-1 text-sm" style="color: var(--md-sys-color-on-surface-variant);">
        Добавьте музыку с тегами жанров в фонотеку
      </p>
    </div>
  {:else}
    <div class="flex-1 overflow-y-auto px-6 py-5">
      <div class="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each genres as genre (genre.name)}
          {@const subtitle = pluralize(genre.trackCount, ["трек", "трека", "треков"])}
          <MediaCard
            title={genre.name}
            {subtitle}
            coverUrl={null}
            placeholderIcon="category"
            showShuffle
            heroKey={`release:genre:${genre.name}`}
            onOpen={() => openGenre(genre.name)}
            onPlay={() => playGenre(genre.name, false)}
            onShuffle={() => playGenre(genre.name, true)}
          />
        {/each}
      </div>
    </div>
  {/if}
</div>

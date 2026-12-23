<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import ViewModeMenu from "$lib/components/ui/ViewModeMenu.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { pluralize } from "$lib/utils/format";
  import { WindowedList } from "$lib/utils/windowedList.svelte";

  const artists = $derived(libraryStore.filteredArtists);
  const gridWindow = new WindowedList();
  const listWindow = new WindowedList();

  $effect(() => {
    void artists.length;
    gridWindow.reset(artists.length);
    listWindow.reset(artists.length);
  });

  function playArtist(artistId: number, shuffle = false) {
    const tracks = libraryStore.getArtistTracks(artistId);
    if (tracks.length > 0) playerStore.playTracks(tracks, 0, { shuffle });
  }

  function openArtistFromRow(artist: (typeof artists)[number]) {
    const key = `artist:${artist.id}`;
    heroStore.captureSourceByKey(key, {
      coverUrl: artist.avatarUrl,
      placeholderIcon: "person",
      circular: true,
      alt: artist.name,
    });
    modalStore.openArtist(artist.id, "tracks");
  }
</script>

<div class="flex h-full flex-col overflow-hidden">
  <!-- Header -->
  <div
    class="flex shrink-0 items-center justify-between border-b px-6 py-3.5"
    style="border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="flex items-baseline gap-2.5">
      <h1 class="text-[length:var(--md-sys-typescale-title-large)] font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
        Исполнители
      </h1>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {artists.length}
      </span>
    </div>

    <ViewModeMenu
      value={libraryStore.artistsViewMode}
      onChange={(mode) => (libraryStore.artistsViewMode = mode)}
    />
  </div>

  {#if artists.length === 0}
    <div class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <Icon name="person_off" size={44} class="mb-3 opacity-50" />
      <p class="text-base font-medium">Исполнители не найдены</p>
    </div>
  {:else if libraryStore.artistsViewMode === "grid"}
    <div
      class="flex-1 overflow-y-auto px-6 py-5"
      onscroll={(e) => gridWindow.maybeExpand(e.currentTarget, artists.length)}
    >
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each gridWindow.visible(artists) as artist (artist.id)}
          <MediaCard
            title={artist.name}
            subtitle="{pluralize(artist.albumCount, ['альбом', 'альбома', 'альбомов'])} · {pluralize(artist.trackCount, ['трек', 'трека', 'треков'])}"
            coverUrl={artist.avatarUrl}
            circular
            placeholderIcon="person"
            heroKey={`artist:${artist.id}`}
            onOpen={() => modalStore.openArtist(artist.id, "tracks")}
            onPlay={() => playArtist(artist.id, false)}
          />
        {/each}
      </div>
    </div>
  {:else}
    <div
      class="flex-1 overflow-y-auto px-6 py-3"
      onscroll={(e) => listWindow.maybeExpand(e.currentTarget, artists.length)}
    >
      <div class="space-y-1">
        {#each listWindow.visible(artists) as artist (artist.id)}
          {@const rowHeroKey = `artist:${artist.id}`}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group flex cursor-pointer items-center gap-3 rounded-[var(--md-sys-shape-card)] px-3 py-2 transition-colors hover:bg-[var(--md-sys-color-surface-container-high)]"
            onclick={() => openArtistFromRow(artist)}
          >
            <div
              data-hero-source={rowHeroKey}
              class="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-full border"
              style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high); visibility: {heroStore.isCoverHidden(rowHeroKey) ? 'hidden' : 'visible'};"
            >
              {#if artist.avatarUrl}
                <img src={artist.avatarUrl} alt={artist.name} class="h-full w-full object-cover" loading="lazy" />
              {:else}
                <Icon name="person" size={24} />
              {/if}
            </div>

            <div class="min-w-0 flex-1">
              <div class="truncate text-sm font-medium">{artist.name}</div>
              <div class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                {pluralize(artist.albumCount, ["альбом", "альбома", "альбомов"])} ·
                {pluralize(artist.trackCount, ["трек", "трека", "треков"])}
              </div>
            </div>

            <div class="flex items-center gap-1.5 opacity-0 transition-opacity group-hover:opacity-100">
              <button
                type="button"
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)]"
                style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
                onclick={(e) => {
                  e.stopPropagation();
                  playArtist(artist.id, false);
                }}
                aria-label="Воспроизвести {artist.name}"
              >
                <Icon name="play_arrow" filled size={20} />
              </button>
              <button
                type="button"
                class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)]"
                style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
                onclick={(e) => {
                  e.stopPropagation();
                  playArtist(artist.id, true);
                }}
                aria-label="Перемешать {artist.name}"
              >
                <Icon name="shuffle" size={18} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>

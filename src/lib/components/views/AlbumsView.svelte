<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import ViewModeMenu from "$lib/components/ui/ViewModeMenu.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { formatDuration, pluralize } from "$lib/utils/format";
  import { coverFallback } from "$lib/utils/coverFallback";
  import { titleMarquee } from "$lib/utils/titleOverflow";
  import type { AlbumSortField } from "$lib/types";
  import { WindowedList } from "$lib/utils/windowedList.svelte";

  const albums = $derived(libraryStore.filteredAlbums);
  const gridWindow = new WindowedList();
  const listWindow = new WindowedList();

  $effect(() => {
    void albums.length;
    gridWindow.reset(albums.length);
    listWindow.reset(albums.length);
  });

  const albumSortOptions: ReadonlyArray<{
    field: AlbumSortField;
    label: string;
    title: string;
  }> = [
    { field: "title", label: "A–Z", title: "По названию (A–Z, А–Я, 1–…)" },
    { field: "artist", label: "Артист", title: "По исполнителю" },
    { field: "year", label: "Дата", title: "По дате записи альбома" },
  ];

  function playAlbum(albumId: number) {
    const tracks = libraryStore.getAlbumTracks(albumId);
    if (tracks.length > 0) playerStore.playTracks(tracks, 0, { shuffle: false });
  }

  function openAlbumFromRow(album: (typeof albums)[number]) {
    const key = `release:album:${album.id}`;
    heroStore.captureSourceByKey(key, {
      coverUrl: album.coverUrl,
      placeholderIcon: "album",
      circular: false,
      alt: album.title,
    });
    modalStore.openRelease(String(album.id), "album");
  }
</script>

<div class="flex h-full flex-col overflow-hidden">
  <!-- Header -->
  <div
    class="flex shrink-0 items-center justify-between border-b px-6 py-3"
    style="border-color: var(--md-sys-color-outline-variant);"
  >
    <div class="flex items-baseline gap-2.5">
      <h1 class="text-xl font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
        Альбомы
      </h1>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {albums.length}
      </span>
    </div>

    <div class="flex items-center gap-2.5">
      <div
        class="inline-flex items-center rounded-[var(--md-sys-shape-button-small)] border p-1"
        style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
        role="group"
        aria-label="Сортировка альбомов"
      >
        {#each albumSortOptions as opt (opt.field)}
          {@const active = libraryStore.albumSortField === opt.field}
          <button
            type="button"
            class="flex h-10 items-center gap-1 rounded-[var(--md-sys-shape-corner-extra-small)] px-3 text-xs font-semibold transition-all duration-150"
            style="background-color: {active
              ? 'var(--md-sys-color-secondary-container)'
              : 'transparent'}; color: {active
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            aria-pressed={active}
            title={opt.title}
            onclick={() => libraryStore.toggleAlbumSort(opt.field)}
          >
            <span>{opt.label}</span>
            {#if active}
              <Icon
                name={libraryStore.albumSortDir === "asc" ? "arrow_upward" : "arrow_downward"}
                size={14}
              />
            {/if}
          </button>
        {/each}
      </div>

      <ViewModeMenu
        value={libraryStore.albumsViewMode}
        onChange={(mode) => (libraryStore.albumsViewMode = mode)}
      />
    </div>
  </div>

  {#if albums.length === 0}
    <div class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <Icon name="album" size={44} class="mb-3 opacity-50" />
      <p class="text-base font-medium">Альбомы не найдены</p>
    </div>
  {:else if libraryStore.albumsViewMode === "grid"}
    <div
      class="flex-1 overflow-y-auto px-6 py-5"
      onscroll={(e) => gridWindow.maybeExpand(e.currentTarget, albums.length)}
    >
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each gridWindow.visible(albums) as album (album.id)}
          <MediaCard
            title={album.title}
            subtitle={album.artistName}
            coverUrl={album.coverUrl}
            heroKey={`release:album:${album.id}`}
            onOpen={() => modalStore.openRelease(String(album.id), "album")}
            onPlay={() => playAlbum(album.id)}
            onSubtitleArtistClick={(artist) => modalStore.openArtist(artist.id, "tracks")}
            subtitleArtists={album.artists ?? [{ id: album.artistId, name: album.artistName }]}
          />
        {/each}
      </div>
    </div>
  {:else}
    <div
      class="flex-1 overflow-y-auto px-6 py-3"
      onscroll={(e) => listWindow.maybeExpand(e.currentTarget, albums.length)}
    >
      <div class="space-y-1">
        {#each listWindow.visible(albums) as album (album.id)}
          {@const rowHeroKey = `release:album:${album.id}`}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group flex cursor-pointer items-center gap-3 rounded-[var(--md-sys-shape-card)] px-3 py-2 transition-colors hover:bg-[var(--md-sys-color-surface-container-high)]"
            onclick={() => openAlbumFromRow(album)}
          >
            <div
              data-hero-source={rowHeroKey}
              class="relative h-11 w-11 shrink-0 overflow-hidden rounded-[var(--md-sys-shape-corner-extra-small)] border"
              style="border-color: var(--md-sys-color-outline-variant); visibility: {heroStore.isCoverHidden(rowHeroKey) ? 'hidden' : 'visible'};"
            >
              {#if album.coverUrl}
                <img src={album.coverUrl} alt={album.title} class="h-full w-full object-cover" loading="lazy" use:coverFallback={album.title} />
              {:else}
                <div class="flex h-full w-full items-center justify-center">
                  <Icon name="album" size={22} />
                </div>
              {/if}
            </div>

            <div class="min-w-0 flex-1">
              <div class="min-w-0 overflow-hidden whitespace-nowrap" use:titleMarquee title={album.title}>
                <span class="title-marquee text-sm font-medium">{album.title}</span>
              </div>
              <ArtistLinks
                artists={album.artists ?? [{ id: album.artistId, name: album.artistName }]}
                fallback={album.artistName}
                onSelect={(artist) => modalStore.openArtist(artist.id, "tracks")}
                class="text-xs"
              />
            </div>

            <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
              {album.year ?? "—"}
            </span>
            <span class="w-24 text-right text-xs" style="color: var(--md-sys-color-on-surface-variant);">
              {pluralize(album.trackCount, ["трек", "трека", "треков"])}
            </span>
            <span class="tabular-nums w-14 text-right text-xs" style="color: var(--md-sys-color-on-surface-variant);">
              {formatDuration(album.totalDurationMs)}
            </span>

            <button
              type="button"
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-0 transition-opacity group-hover:opacity-100"
              style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
              onclick={(e) => {
                e.stopPropagation();
                playAlbum(album.id);
              }}
              aria-label="Воспроизвести {album.title}"
            >
              <Icon name="play_arrow" filled size={20} />
            </button>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>

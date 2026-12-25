<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { trackMenuStore } from "$lib/stores/trackMenu.svelte";
  import type { ArtistTab } from "$lib/types";
  import { formatDuration, pluralize } from "$lib/utils/format";
  import { titleMarquee } from "$lib/utils/titleOverflow";
  import { WindowedList } from "$lib/utils/windowedList.svelte";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  interface Props {
    artistId: number;
    activeTab: ArtistTab;
  }

  let { artistId, activeTab }: Props = $props();

  const artist = $derived(libraryStore.getArtistById(artistId));
  const tracks = $derived(libraryStore.getArtistTracks(artistId));
  const albums = $derived(libraryStore.getArtistAlbums(artistId));
  const heroKey = $derived(`artist:${artistId}`);
  const avatarHidden = $derived(heroStore.isTargetHidden(heroKey));
  const trackWindow = new WindowedList();

  $effect(() => {
    void tracks.length;
    trackWindow.reset(tracks.length);
  });

  function bindHeroTarget(node: HTMLElement) {
    const cleanup = heroStore.registerTarget(heroKey, node, {
      coverUrl: artist?.avatarUrl ?? null,
      placeholderIcon: "person",
      circular: true,
      alt: artist?.name ?? "",
    });
    return { destroy: cleanup };
  }

  function playAlbum(albumId: number) {
    const albumTracks = libraryStore.getAlbumTracks(albumId);
    if (albumTracks.length > 0) {
      playerStore.playTracks(albumTracks, 0, { shuffle: false });
    }
  }
</script>

{#if artist}
  <div class="grid h-full grid-cols-1 gap-6 px-6 pb-6 pt-18 md:grid-cols-[300px_minmax(0,1fr)]">
    <!-- Left Column: Circular Avatar + Artist Info + Play/Shuffle -->
    <div class="flex flex-col items-center text-center">
      <div
        use:bindHeroTarget
        class="flex h-56 w-56 items-center justify-center overflow-hidden rounded-full border shadow-lg"
        style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); visibility: {avatarHidden ? 'hidden' : 'visible'};"
      >
        {#if artist.avatarUrl}
          <img src={artist.avatarUrl} alt={artist.name} class="h-full w-full object-cover" />
        {:else}
          <Icon name="person" size={76} class="opacity-60" />
        {/if}
      </div>

      <h2 class="mt-4 text-[length:var(--md-sys-typescale-title-large)] font-semibold" style="color: var(--md-sys-color-on-surface);">
        {artist.name}
      </h2>

      <p class="mt-1 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {pluralize(albums.length, ["альбом", "альбома", "альбомов"])} /
        {pluralize(tracks.length, ["трек", "трека", "треков"])}
      </p>

      <div class="mt-5 flex items-center gap-3">
        <button
          type="button"
          class="flex h-12 min-w-[140px] items-center justify-center gap-2 rounded-[var(--md-sys-shape-fab)] px-8 font-medium shadow-sm transition-transform hover:scale-[1.02] active:scale-95 disabled:opacity-40"
          style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
          onclick={() => playerStore.playTracks(tracks, 0, { shuffle: false })}
          disabled={tracks.length === 0}
        >
          <Icon name="play_arrow" filled size={22} />
          <span class="text-sm">Слушать</span>
        </button>

        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-transform hover:scale-105 active:scale-95 disabled:opacity-40"
          style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
          onclick={() => playerStore.playTracks(tracks, 0, { shuffle: true })}
          disabled={tracks.length === 0}
          title="Вперемешку"
          aria-label="Слушать треки артиста вперемешку"
        >
          <Icon name="shuffle" size={20} />
        </button>
      </div>
    </div>

    <!-- Right Column: Segmented Tabs + Tracks / Albums -->
    <div class="flex min-h-0 flex-col">
      <!-- M3 Segmented Button (high-contrast Primary fill) -->
      <div
        class="mb-4 inline-flex w-fit items-center rounded-full border p-1"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
        role="tablist"
        aria-label="Вкладки исполнителя"
        use:rovingKeynav={{ selector: "[role=tab]", orientation: "horizontal" }}
      >
        <button
          type="button"
          role="tab"
          aria-controls="artist-tab-panel"
          aria-selected={activeTab === "tracks"}
          class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
          style="background-color: {activeTab === 'tracks'
            ? 'var(--md-sys-color-secondary-container)'
            : 'transparent'}; color: {activeTab === 'tracks'
            ? 'var(--md-sys-color-on-secondary-container)'
            : 'var(--md-sys-color-on-surface-variant)'};"
          onclick={() => modalStore.setArtistTab("tracks")}
        >
          {#if activeTab === "tracks"}
            <Icon name="check" size={16} />
          {:else}
            <Icon name="check" size={16} class="invisible" />
          {/if}
          <span>Треки</span>
        </button>

        <button
          type="button"
          role="tab"
          aria-controls="artist-tab-panel"
          aria-selected={activeTab === "albums"}
          class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
          style="background-color: {activeTab === 'albums'
            ? 'var(--md-sys-color-secondary-container)'
            : 'transparent'}; color: {activeTab === 'albums'
            ? 'var(--md-sys-color-on-secondary-container)'
            : 'var(--md-sys-color-on-surface-variant)'};"
          onclick={() => modalStore.setArtistTab("albums")}
        >
          {#if activeTab === "albums"}
            <Icon name="check" size={16} />
          {:else}
            <Icon name="check" size={16} class="invisible" />
          {/if}
          <span>Альбомы</span>
        </button>
      </div>

      <!-- Tab Content -->
      <div
        id="artist-tab-panel"
        role="tabpanel"
        class="min-h-0 flex-1 overflow-y-auto pr-3"
        onscroll={(e) => trackWindow.maybeExpand(e.currentTarget, tracks.length)}
      >
        {#if activeTab === "tracks"}
          <div class="space-y-1">
            {#each trackWindow.visible(tracks) as track, idx (track.id)}
              {@const isActive = playerStore.currentTrackId === track.id}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="group flex cursor-pointer items-center gap-3 rounded-[var(--md-sys-shape-card)] px-3 py-2 transition-colors"
                style="background-color: {isActive
                  ? 'var(--md-sys-color-primary-container)'
                  : 'transparent'}; color: {isActive
                  ? 'var(--md-sys-color-on-primary-container)'
                  : 'var(--md-sys-color-on-surface)'};"
                class:hover:bg-[var(--md-sys-color-surface-container-high)]={!isActive}
                tabindex="0"
                role="button"
                aria-label="Воспроизвести {track.title}"
                onclick={() => playerStore.playTracks(tracks, idx, { shuffle: false })}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    playerStore.playTracks(tracks, idx, { shuffle: false });
                  }
                }}
                oncontextmenu={(e) =>
                  trackMenuStore.openAtCursor({ track, tracks, index: idx }, e)}
              >
                <div class="flex w-8 shrink-0 items-center justify-center">
                  {#if isActive && playerStore.isPlaying}
                    <Icon name="graphic_eq" size={18} />
                  {:else}
                    <span class="tabular-nums text-xs text-[color:var(--md-sys-color-on-surface-variant)] group-hover:hidden">
                      {idx + 1}.
                    </span>
                    <Icon name="play_arrow" filled size={20} class="hidden group-hover:inline-flex" />
                  {/if}
                </div>

                <div class="min-w-0 flex-1">
                  <div class="min-w-0 overflow-hidden whitespace-nowrap" use:titleMarquee title={track.title}>
                    <span class="title-marquee text-sm font-medium">{track.title}</span>
                  </div>
                </div>

                <div class="flex shrink-0 items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100" class:opacity-100={track.isFavorite}>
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
                    aria-label="Избранное"
                  >
                    <Icon name="favorite" filled={track.isFavorite} size={18} />
                  </button>
                  <button
                    type="button"
                    class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
                    onclick={(e) => {
                      e.stopPropagation();
                      playlistMenuStore.open(track.id, e);
                    }}
                    aria-label="Добавить в плейлист"
                  >
                    <Icon name="add" size={19} />
                  </button>
                </div>

                <span class="tabular-nums w-11 shrink-0 text-right text-xs opacity-80">
                  {formatDuration(track.durationMs)}
                </span>
              </div>
            {/each}
          </div>
        {:else}
          <!-- Max 3 columns grid of albums -->
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
            {#each albums as album (album.id)}
              <MediaCard
                title={album.title}
                subtitle={album.year ? String(album.year) : "Альбом"}
                coverUrl={album.coverUrl}
                heroKey={`release:album:${album.id}`}
                onOpen={() => modalStore.openRelease(String(album.id), "album")}
                onPlay={() => playAlbum(album.id)}
              />
            {/each}
          </div>
        {/if}
      </div>
    </div>
  </div>
{:else}
  <div class="flex h-full items-center justify-center text-sm text-[color:var(--md-sys-color-on-surface-variant)]">
    Исполнитель не найден
  </div>
{/if}

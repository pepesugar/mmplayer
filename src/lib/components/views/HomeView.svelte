<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { trackMenuStore } from "$lib/stores/trackMenu.svelte";
  import { formatDuration, pluralize } from "$lib/utils/format";
  import { coverFallback } from "$lib/utils/coverFallback";
  import { titleMarquee } from "$lib/utils/titleOverflow";

  const hasSearch = $derived(libraryStore.searchQuery.trim().length > 0);

  function playMix(mixId: string) {
    const view = libraryStore.getReleaseView(mixId, "mix");
    if (view) playerStore.playTracks(view.tracks, 0, { shuffle: false });
  }

  function playPlaylist(playlistId: string, shuffle: boolean) {
    const view = libraryStore.getReleaseView(playlistId, "playlist");
    if (view) playerStore.playTracks(view.tracks, 0, { shuffle });
  }

  function playAlbum(albumId: number) {
    const tracks = libraryStore.getAlbumTracks(albumId);
    if (tracks.length > 0) playerStore.playTracks(tracks, 0, { shuffle: false });
  }
</script>

<div class="h-full overflow-y-auto px-6 py-5">
  {#if hasSearch}
    <div class="space-y-7">
      <div class="flex items-center justify-between">
        <h1 class="text-[length:var(--md-sys-typescale-title-large)] font-semibold" style="color: var(--md-sys-color-on-surface);">
          Результаты поиска: «{libraryStore.searchQuery.trim()}»
        </h1>
      </div>

      {#if libraryStore.filteredTracks.length === 0 && libraryStore.filteredAlbums.length === 0 && libraryStore.filteredArtists.length === 0}
        <div
          class="flex flex-col items-center justify-center rounded-[var(--md-sys-shape-fab)] border py-16 text-center"
          style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
        >
          <Icon name="search_off" size={44} class="mb-3 opacity-60" />
          <p class="text-base font-medium">Ничего не найдено</p>
          <p class="mt-1 text-sm" style="color: var(--md-sys-color-on-surface-variant);">
            Попробуйте изменить запрос
          </p>
        </div>
      {/if}

      {#if libraryStore.filteredTracks.length > 0}
        <section>
          <h2 class="mb-3 text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
            Треки ({libraryStore.filteredTracks.length})
          </h2>
          <div class="space-y-1">
            {#each libraryStore.filteredTracks.slice(0, 8) as track, idx (track.id)}
              {@const active = playerStore.currentTrackId === track.id}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="group flex cursor-pointer items-center gap-3 rounded-[var(--md-sys-shape-card)] px-3 py-2 transition-colors hover:bg-[var(--md-sys-color-surface-container-high)]"
                style={active
                  ? "background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
                  : ""}
                onclick={() => playerStore.playTracks(libraryStore.filteredTracks, idx)}
                oncontextmenu={(e) =>
                  trackMenuStore.openAtCursor(
                    { track, tracks: libraryStore.filteredTracks, index: idx },
                    e
                  )}
              >
                <div class="h-10 w-10 shrink-0 overflow-hidden rounded-[var(--md-sys-shape-corner-extra-small)]">
                  {#if track.albumCoverUrl}
                    <img src={track.albumCoverUrl} alt={track.albumTitle} class="h-full w-full object-cover" use:coverFallback={track.albumTitle} />
                  {/if}
                </div>
                <div class="min-w-0 flex-1">
                  <div class="min-w-0 overflow-hidden whitespace-nowrap" use:titleMarquee title={track.title}>
                    <span class="title-marquee text-sm font-medium">{track.title}</span>
                  </div>
                  <div class="truncate text-xs text-[color:var(--md-sys-color-on-surface-variant)]">
                    <ArtistLinks
                      artists={track.artists}
                      fallback={track.artistName}
                      onSelect={(artist) => modalStore.openArtist(artist.id)}
                      class="text-xs"
                    />
                    ·
                    <button
                      type="button"
                      class="hover:underline"
                      onclick={(e) => {
                        e.stopPropagation();
                        modalStore.openRelease(String(track.albumId), "album");
                      }}
                    >
                      {track.albumTitle}
                    </button>
                  </div>
                </div>
                <span class="tabular-nums shrink-0 text-xs text-[color:var(--md-sys-color-on-surface-variant)]">{formatDuration(track.durationMs)}</span>
              </div>
            {/each}
          </div>
        </section>
      {/if}

      {#if libraryStore.filteredAlbums.length > 0}
        <section>
          <h2 class="mb-3 text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
            Альбомы ({libraryStore.filteredAlbums.length})
          </h2>
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-7">
            {#each libraryStore.filteredAlbums as album (album.id)}
              <MediaCard
                title={album.title}
                subtitle={album.artistName}
                coverUrl={album.coverUrl}
                heroKey={`release:album:${album.id}`}
                onOpen={() => modalStore.openRelease(String(album.id), "album")}
                onPlay={() => playAlbum(album.id)}
                onSubtitleArtistClick={(artist) => modalStore.openArtist(artist.id)}
                subtitleArtists={album.artists ?? [{ id: album.artistId, name: album.artistName }]}
              />
            {/each}
          </div>
        </section>
      {/if}

      {#if libraryStore.filteredArtists.length > 0}
        <section>
          <h2 class="mb-3 text-base font-semibold" style="color: var(--md-sys-color-on-surface);">
            Исполнители ({libraryStore.filteredArtists.length})
          </h2>
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-7">
            {#each libraryStore.filteredArtists as artist (artist.id)}
              <MediaCard
                title={artist.name}
                subtitle={pluralize(artist.trackCount, ["трек", "трека", "треков"])}
                coverUrl={artist.avatarUrl}
                circular
                placeholderIcon="person"
                heroKey={`artist:${artist.id}`}
                onOpen={() => modalStore.openArtist(artist.id)}
                onPlay={() => playerStore.playTracks(libraryStore.getArtistTracks(artist.id), 0)}
              />
            {/each}
          </div>
        </section>
      {/if}
    </div>
  {:else}
    <div class="space-y-8 pb-4">
      {#if libraryStore.tracks.length === 0 && !libraryStore.loading}
        <div
          class="flex flex-col items-center justify-center rounded-[var(--md-sys-shape-fab)] border border-dashed px-6 py-16 text-center"
          style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
        >
          <Icon name="library_music" size={48} class="mb-3 opacity-65" />
          <h2 class="text-lg font-semibold" style="color: var(--md-sys-color-on-surface);">
            Фонотека пока пуста
          </h2>
          <p class="mt-1.5 max-w-md text-sm" style="color: var(--md-sys-color-on-surface-variant);">
            Добавьте папку с музыкой (FLAC, MP3, Opus, OGG), чтобы проиндексировать треки и сформировать миксы.
          </p>
          <button
            type="button"
            class="mt-5 inline-flex items-center gap-2 rounded-[var(--md-sys-shape-button-small)] px-5 py-2.5 text-sm font-medium transition-transform hover:scale-[1.02] active:scale-95"
            style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
            onclick={() => modalStore.openSettings("storage")}
          >
            <Icon name="folder_open" size={20} />
            <span>Добавить папку в настройках</span>
          </button>
        </div>
      {:else}
      <!-- Section 1: Миксы (5 крупных карточек) -->
      {#if libraryStore.mixes.length > 0}
      <section>
        <div class="mb-3 flex items-center gap-2">
          <Icon name="music_note" size={22} class="text-[var(--md-sys-color-primary)]" />
          <h2 class="text-lg font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
            Миксы
          </h2>
        </div>
        <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
          {#each libraryStore.mixes as mix (mix.id)}
            <MediaCard
              title={mix.title}
              subtitle={mix.subtitle}
              coverUrl={mix.coverUrl}
              coverUrls={mix.coverUrls}
              heroKey={`release:mix:${mix.id}`}
              onOpen={() => modalStore.openRelease(mix.id, "mix")}
              onPlay={() => playMix(mix.id)}
            />
          {/each}
        </div>
      </section>
      {/if}

      <!-- Section 2: Плейлисты (до 7, скрывается если пусто) -->
      {#if libraryStore.visiblePlaylists.length > 0}
        <section>
          <div class="mb-3 flex items-center gap-2">
            <Icon name="queue_music" size={22} class="text-[var(--md-sys-color-primary)]" />
            <h2 class="text-lg font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
              Плейлисты
            </h2>
          </div>
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-7">
            {#each libraryStore.visiblePlaylists as playlist (playlist.id)}
              {@const playlistSubtitle =
                playlist.isFavorites && libraryStore.favoriteAlbums.length > 0
                  ? `${pluralize(playlist.trackIds.length, ["трек", "трека", "треков"])} · ${pluralize(libraryStore.favoriteAlbums.length, ["альбом", "альбома", "альбомов"])}`
                  : pluralize(playlist.trackIds.length, ["трек", "трека", "треков"])}
              <MediaCard
                title={playlist.name}
                subtitle={playlistSubtitle}
                coverUrl={playlist.coverUrl}
                coverUrls={playlist.coverUrls}
                showShuffle
                heroKey={`release:playlist:${playlist.id}`}
                onOpen={() => modalStore.openRelease(playlist.id, "playlist")}
                onPlay={() => playPlaylist(playlist.id, false)}
                onShuffle={() => playPlaylist(playlist.id, true)}
              />
            {/each}
          </div>
        </section>
      {/if}

      <!-- Section 3: Недавно добавлено (7 последних альбомов, скрывается если пусто) -->
      {#if libraryStore.recentAlbums.length > 0}
        <section>
          <div class="mb-3 flex items-center gap-2">
            <Icon name="play_arrow" filled size={22} class="text-[var(--md-sys-color-primary)]" />
            <h2 class="text-lg font-semibold tracking-tight" style="color: var(--md-sys-color-on-surface);">
              Недавно добавлено
            </h2>
          </div>
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-7">
            {#each libraryStore.recentAlbums as album (album.id)}
              <MediaCard
                title={album.title}
                subtitle={album.artistName}
                coverUrl={album.coverUrl}
                heroKey={`release:album:${album.id}`}
                onOpen={() => modalStore.openRelease(String(album.id), "album")}
                onPlay={() => playAlbum(album.id)}
                onSubtitleArtistClick={(artist) => modalStore.openArtist(artist.id)}
                subtitleArtists={album.artists ?? [{ id: album.artistId, name: album.artistName }]}
              />
            {/each}
          </div>
        </section>
      {/if}
      {/if}
    </div>
  {/if}
</div>

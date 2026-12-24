<script lang="ts">
  import CoverArt from "$lib/components/ui/CoverArt.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { trackMenuStore } from "$lib/stores/trackMenu.svelte";
  import type { FavoritesTab, ReleaseKind } from "$lib/types";
  import { formatDuration, pluralize } from "$lib/utils/format";
  import { titleMarquee } from "$lib/utils/titleOverflow";
  import { WindowedList } from "$lib/utils/windowedList.svelte";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  interface Props {
    releaseId: string;
    kind: ReleaseKind;
    activeTab?: FavoritesTab;
  }

  let { releaseId, kind, activeTab = "tracks" }: Props = $props();

  const release = $derived(libraryStore.getReleaseView(releaseId, kind));
  const isFavorites = $derived(Boolean(release?.isFavorites));
  const favoriteAlbums = $derived(isFavorites ? libraryStore.favoriteAlbums : []);
  const heroKey = $derived(`release:${kind}:${releaseId}`);
  const coverHidden = $derived(heroStore.isTargetHidden(heroKey));
  const trackWindow = new WindowedList();

  $effect(() => {
    void release?.tracks.length;
    trackWindow.reset(release?.tracks.length ?? 0);
  });

  function playAlbum(albumId: number) {
    const albumTracks = libraryStore.getAlbumTracks(albumId);
    if (albumTracks.length > 0) {
      playerStore.playTracks(albumTracks, 0, { shuffle: false });
    }
  }

  function bindHeroTarget(node: HTMLElement) {
    const cleanup = heroStore.registerTarget(heroKey, node, {
      coverUrl: release?.coverUrl ?? null,
      coverUrls: release?.coverUrls,
      placeholderIcon: "album",
      circular: false,
      alt: release?.title ?? "",
    });
    return { destroy: cleanup };
  }

  /** Пользовательский плейлист: доступны меню управления и смена обложки. */
  const isEditablePlaylist = $derived(kind === "playlist" && !isFavorites);
</script>

{#if release}
  <div class="grid h-full grid-cols-1 gap-6 px-6 pb-6 pt-18 md:grid-cols-[310px_minmax(0,1fr)]">
    <!-- Left Column: Cover + Info + Play/Shuffle -->
    <div class="flex flex-col items-center text-center">
      <div
        use:bindHeroTarget
        class="group relative aspect-square w-64 overflow-hidden rounded-[var(--md-sys-shape-fab)] border shadow-lg"
        style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); visibility: {coverHidden ? 'hidden' : 'visible'};"
      >
        <CoverArt
          coverUrl={release.coverUrl}
          coverUrls={release.coverUrls}
          alt={release.title}
          placeholderIcon="album"
          placeholderSize={64}
          loading="eager"
        />
        {#if isEditablePlaylist}
          <button
            type="button"
            class="absolute right-3 bottom-3 flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-corner-extra-small)] opacity-0 shadow-lg transition-all duration-200 group-hover:opacity-100"
            style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
            onclick={(e) => playlistEditStore.open(release.id, e)}
            title="Управление плейлистом"
            aria-label="Управление плейлистом"
          >
            <Icon name="more_vert" size={19} />
          </button>
        {/if}
      </div>

      <div class="mt-4 flex w-full max-w-[270px] items-center justify-center gap-2">
        <h2
          class="truncate text-lg font-semibold"
          style="color: var(--md-sys-color-on-surface);"
          title={release.title}
        >
          {release.title}
        </h2>
        {#if !isFavorites && kind !== "genre" && kind !== "mix" && kind !== "playlist"}
          <button
            type="button"
            class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: {release.isFavorite
              ? 'var(--md-sys-color-primary)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => libraryStore.toggleReleaseFavorite(release.id, release.kind)}
            title="В избранное"
            aria-label="Добавить релиз в избранное"
          >
            <Icon name="favorite" filled={release.isFavorite} size={20} />
          </button>
        {/if}
        {#if isEditablePlaylist}
          <button
            type="button"
            class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: var(--md-sys-color-on-surface-variant);"
            onclick={(e) => playlistEditStore.open(release.id, e)}
            title="Управление плейлистом"
            aria-label="Управление плейлистом"
          >
            <Icon name="more_vert" size={20} />
          </button>
        {/if}
      </div>

      {#if release.artists && release.artists.length > 1}
        <div class="mt-0.5 flex w-full max-w-[270px] justify-center">
          <ArtistLinks
            artists={release.artists}
            onSelect={(artist) => modalStore.openArtist(artist.id, "tracks")}
            class="max-w-full text-sm font-medium"
            color="var(--md-sys-color-primary)"
            maxVisible={2}
          />
        </div>
      {:else if release.artistId !== null}
        <button
          type="button"
          class="mt-0.5 w-full max-w-[270px] truncate text-center text-sm font-medium hover:underline"
          style="color: var(--md-sys-color-primary);"
          onclick={() => modalStore.openArtist(release.artistId!, "tracks")}
        >
          {release.subtitle}
        </button>
      {:else}
        <p class="mt-0.5 w-full max-w-[270px] truncate text-center text-sm" style="color: var(--md-sys-color-on-surface-variant);">
          {release.subtitle}
        </p>
      {/if}

      <div class="mt-1 flex items-center gap-2 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {#if isFavorites}
          <span>
            {pluralize(favoriteAlbums.length, ["альбом", "альбома", "альбомов"])} /
            {pluralize(release.tracks.length, ["трек", "трека", "треков"])}
          </span>
        {:else}
          {#if release.year}
            <span class="tabular-nums">{release.year}</span>
            <span>·</span>
          {/if}
          <span>{pluralize(release.tracks.length, ["трек", "трека", "треков"])}</span>
        {/if}
      </div>

      <div class="mt-5 flex items-center gap-3">
        <button
          type="button"
          class="flex h-12 min-w-[140px] items-center justify-center gap-2 rounded-[var(--md-sys-shape-fab)] px-8 font-medium shadow-sm transition-transform hover:scale-[1.02] active:scale-95 disabled:opacity-40"
          style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
          onclick={() => playerStore.playTracks(release.tracks, 0, { shuffle: false })}
          disabled={release.tracks.length === 0}
        >
          <Icon name="play_arrow" filled size={22} />
          <span class="text-sm">Слушать</span>
        </button>

        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-transform hover:scale-105 active:scale-95 disabled:opacity-40"
          style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
          onclick={() => playerStore.playTracks(release.tracks, 0, { shuffle: true })}
          disabled={release.tracks.length === 0}
          title="Вперемешку"
          aria-label="Слушать вперемешку"
        >
          <Icon name="shuffle" size={20} />
        </button>
      </div>
    </div>

    <!-- Right Column: Optional Favorites Tabs + Scrollable content -->
    <div class="flex min-h-0 flex-col">
      {#if isFavorites}
        <!-- M3 Segmented Button (matching ArtistModalContent) -->
        <div
          class="mb-4 inline-flex w-fit items-center rounded-full border p-1"
          style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
          role="tablist"
          aria-label="Вкладки релиза"
          use:rovingKeynav={{ selector: "[role=tab]", orientation: "horizontal" }}
        >
          <button
            type="button"
            role="tab"
            aria-controls="release-tab-panel"
            aria-selected={activeTab === "tracks"}
            class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
            style="background-color: {activeTab === 'tracks'
              ? 'var(--md-sys-color-secondary-container)'
              : 'transparent'}; color: {activeTab === 'tracks'
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => modalStore.setReleaseTab("tracks")}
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
            aria-controls="release-tab-panel"
            aria-selected={activeTab === "albums"}
            class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
            style="background-color: {activeTab === 'albums'
              ? 'var(--md-sys-color-secondary-container)'
              : 'transparent'}; color: {activeTab === 'albums'
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => modalStore.setReleaseTab("albums")}
          >
            {#if activeTab === "albums"}
              <Icon name="check" size={16} />
            {:else}
              <Icon name="check" size={16} class="invisible" />
            {/if}
            <span>Альбомы</span>
          </button>
        </div>
      {/if}

      <div
        id="release-tab-panel"
        role="tabpanel"
        class="flex min-h-0 flex-1 flex-col overflow-y-auto pr-3"
        onscroll={(e) => trackWindow.maybeExpand(e.currentTarget, release.tracks.length)}
      >
        {#if isFavorites && activeTab === "albums"}
          {#if favoriteAlbums.length === 0}
            <div class="flex flex-1 flex-col items-center justify-center gap-2 text-center text-sm text-[color:var(--md-sys-color-on-surface-variant)]">
              <Icon name="album" size={36} class="opacity-60" />
              <span>В избранном пока нет альбомов</span>
            </div>
          {:else}
            <!-- Max 3 columns grid of favorite albums -->
            <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
              {#each favoriteAlbums as album (album.id)}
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
          {/if}
        {:else if release.tracks.length === 0}
          <div class="flex flex-1 flex-col items-center justify-center gap-2 text-center text-sm text-[color:var(--md-sys-color-on-surface-variant)]">
            {#if isFavorites}
              <Icon name="favorite" size={36} class="opacity-60" />
              <span>В избранном пока нет треков</span>
            {:else}
              <span>В этом списке пока нет треков</span>
            {/if}
          </div>
        {:else}
          <div class="space-y-1">
            {#each trackWindow.visible(release.tracks) as track, idx (track.id)}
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
                onclick={() => playerStore.playTracks(release.tracks, idx, { shuffle: false })}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    playerStore.playTracks(release.tracks, idx, { shuffle: false });
                  }
                }}
                oncontextmenu={(e) =>
                  trackMenuStore.openAtCursor(
                    {
                      track,
                      tracks: release.tracks,
                      index: idx,
                      playlistId:
                        release.kind === "playlist" && !isFavorites
                          ? release.id
                          : null,
                    },
                    e
                  )}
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
                  {#if release.kind !== "album"}
                    <ArtistLinks
                      artists={track.artists}
                      fallback={track.artistName}
                      onSelect={(artist) => modalStore.openArtist(artist.id, "tracks")}
                      class="max-w-full text-xs text-[color:var(--md-sys-color-on-surface-variant)]"
                    />
                  {/if}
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
                    title="Добавить в плейлист"
                    aria-label="Добавить в плейлист"
                  >
                    <Icon name="add" size={19} />
                  </button>
                  {#if release.kind === "playlist" && !isFavorites}
                    <button
                      type="button"
                      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-80 transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] hover:opacity-100"
                      onclick={(e) => {
                        e.stopPropagation();
                        libraryStore.removeTrackFromPlaylist(release.id, track.id);
                      }}
                      title="Удалить из плейлиста"
                      aria-label="Удалить из плейлиста"
                    >
                      <Icon name="delete" size={18} />
                    </button>
                  {/if}
                </div>

                <span class="tabular-nums w-11 shrink-0 text-right text-xs opacity-80">
                  {formatDuration(track.durationMs)}
                </span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  </div>
{:else}
  <div class="flex h-full items-center justify-center text-sm text-[color:var(--md-sys-color-on-surface-variant)]">
    Релиз не найден
  </div>
{/if}

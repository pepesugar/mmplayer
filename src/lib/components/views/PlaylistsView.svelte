<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import MediaCard from "$lib/components/ui/MediaCard.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { pluralize } from "$lib/utils/format";
  import { WindowedList } from "$lib/utils/windowedList.svelte";

  const playlists = $derived(libraryStore.playlists);
  const lastImport = $derived(libraryStore.lastImport);
  const gridWindow = new WindowedList();

  $effect(() => {
    void playlists.length;
    gridWindow.reset(playlists.length);
  });

  let newPlaylistName = $state("");
  let creating = $state(false);
  let importing = $state(false);

  function playPlaylist(playlistId: string, shuffle: boolean) {
    const view = libraryStore.getReleaseView(playlistId, "playlist");
    if (view && view.tracks.length > 0) {
      playerStore.playTracks(view.tracks, 0, { shuffle });
    }
  }

  function openPlaylist(playlistId: string) {
    modalStore.openRelease(playlistId, "playlist");
  }

  function submitCreate(event: SubmitEvent) {
    event.preventDefault();
    const name = newPlaylistName.trim();
    if (!name || creating) return;
    creating = true;
    const created = libraryStore.createPlaylist(name);
    if (created) {
      newPlaylistName = "";
      modalStore.openRelease(created.id, "playlist");
    }
    creating = false;
  }

  async function importPlaylist() {
    if (importing) return;
    importing = true;
    await libraryStore.importPlaylist();
    importing = false;
  }

  function dismissImport() {
    libraryStore.lastImport = null;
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
        Плейлисты
      </h1>
      <span class="tabular-nums text-xs" style="color: var(--md-sys-color-on-surface-variant);">
        {playlists.length}
      </span>
    </div>

      <button
        type="button"
        class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] border px-4 text-sm font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
        onclick={importPlaylist}
        disabled={importing}
        title="Импортировать плейлист из файла M3U8"
      >
        <Icon name="file_upload" size={18} />
        Импорт
      </button>
      <!-- Создать плейлист -->
      <form onsubmit={submitCreate} class="flex items-center gap-2">
      <input
        type="text"
        bind:value={newPlaylistName}
        placeholder="Название плейлиста"
        maxlength="80"
        class="h-10 w-56 rounded-[var(--md-sys-shape-text-field)] border px-4 text-sm outline-none transition-[width] transition-colors placeholder:text-[var(--md-sys-color-on-surface-variant)] focus:w-72"
        style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
        aria-label="Название нового плейлиста"
      />
      <button
        type="submit"
        class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] px-4 text-sm font-semibold shadow-sm transition-transform hover:brightness-105 active:scale-95 disabled:opacity-50"
        style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
        disabled={!newPlaylistName.trim() || creating}
      >
        <Icon name="add" size={18} />
        Создать
      </button>
    </form>
  </div>

  <!-- Плашка результата импорта -->
  {#if lastImport}
    <div
      class="mx-6 mt-3 flex shrink-0 items-center gap-2 rounded-[var(--md-sys-shape-card)] border px-4 py-2 text-xs"
      style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); border-color: var(--md-sys-color-outline-variant);"
      role="status"
    >
      <Icon name="check_circle" size={16} class="shrink-0" />
      <span>
        Плейлист импортирован: {pluralize(lastImport.resolved, ["трек", "трека", "треков"])} найдено
        {#if lastImport.skipped > 0}
          · {pluralize(lastImport.skipped, ["трек", "трека", "треков"])} не найдено в фонотеке и пропущено
        {/if}
      </span>
      <button
        type="button"
        class="-my-2 ml-auto flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_12%,transparent)]"
        onclick={dismissImport}
        aria-label="Скрыть результат импорта"
      >
        <Icon name="close" size={13} />
      </button>
    </div>
  {/if}

  {#if playlists.length === 0}
    <div class="flex flex-1 flex-col items-center justify-center p-8 text-center">
      <Icon name="library_music" size={44} class="mb-3 opacity-50" />
      <p class="text-base font-medium">Плейлистов пока нет</p>
      <p class="mt-1 text-sm" style="color: var(--md-sys-color-on-surface-variant);">
        Создайте первый плейлист с названием выше
      </p>
    </div>
  {:else}
    <div
      class="flex-1 overflow-y-auto px-6 py-5"
      onscroll={(e) => gridWindow.maybeExpand(e.currentTarget, playlists.length)}
    >
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
        {#each gridWindow.visible(playlists) as playlist (playlist.id)}
          {@const subtitle = pluralize(playlist.trackIds.length, ["трек", "трека", "треков"])}
          <MediaCard
            title={playlist.name}
            {subtitle}
            coverUrl={playlist.coverUrl}
            coverUrls={playlist.coverUrls}
            placeholderIcon="queue_music"
            showShuffle
            heroKey={`release:playlist:${playlist.id}`}
            onOpen={() => openPlaylist(playlist.id)}
            onPlay={() => playPlaylist(playlist.id, false)}
            onShuffle={() => playPlaylist(playlist.id, true)}
            onContextMenu={(event) => {
              if (playlist.isFavorites) return;
              playlistEditStore.open(playlist.id, event);
            }}
          />
        {/each}
      </div>
    </div>
  {/if}
</div>

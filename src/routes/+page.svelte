<script lang="ts">
  import Header from "$lib/components/layout/Header.svelte";
  import MiniPlayer from "$lib/components/layout/MiniPlayer.svelte";
  import Sidebar from "$lib/components/layout/Sidebar.svelte";
  import ModalHost from "$lib/components/modals/ModalHost.svelte";
  import AudioPanel from "$lib/components/player/AudioPanel.svelte";
  import FullscreenPlayer from "$lib/components/player/FullscreenPlayer.svelte";
  import QueuePanel from "$lib/components/player/QueuePanel.svelte";
  import AddToPlaylistMenu from "$lib/components/ui/AddToPlaylistMenu.svelte";
  import HeroCoverOverlay from "$lib/components/ui/HeroCoverOverlay.svelte";
  import PlaylistEditDialogs from "$lib/components/ui/PlaylistEditDialogs.svelte";
  import PlaylistEditMenu from "$lib/components/ui/PlaylistEditMenu.svelte";
  import TrackContextMenu from "$lib/components/ui/TrackContextMenu.svelte";
  import AlbumsView from "$lib/components/views/AlbumsView.svelte";
  import ArtistsView from "$lib/components/views/ArtistsView.svelte";
  import GenresView from "$lib/components/views/GenresView.svelte";
  import HomeView from "$lib/components/views/HomeView.svelte";
  import PlaylistsView from "$lib/components/views/PlaylistsView.svelte";
  import TracksView from "$lib/components/views/TracksView.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { m3Toast } from "$lib/utils/motion";
</script>

<div
  class="flex h-screen w-screen flex-col overflow-hidden"
  style="background-color: var(--md-sys-color-background);"
>
  <!-- Main Workspace: Deep Navigation Rail + Elevated Island -->
  <div class="flex min-h-0 flex-1 overflow-hidden">
    <Sidebar />

    <div
      class="flex min-w-0 flex-1 flex-col overflow-hidden rounded-tl-2xl border-l border-t"
      style="background-color: var(--md-sys-color-surface); border-color: var(--md-sys-color-island-border);"
    >
      <Header />

      <main class="min-h-0 flex-1 overflow-hidden">
        {#if libraryStore.activeSection === "home"}
          <HomeView />
        {:else if libraryStore.activeSection === "tracks"}
          <TracksView />
        {:else if libraryStore.activeSection === "albums"}
          <AlbumsView />
        {:else if libraryStore.activeSection === "artists"}
          <ArtistsView />
        {:else if libraryStore.activeSection === "genres"}
          <GenresView />
        {:else if libraryStore.activeSection === "playlists"}
          <PlaylistsView />
        {/if}
      </main>
    </div>
  </div>

  <!-- Bottom Persistent MiniPlayer -->
  <MiniPlayer />
</div>

<!-- Overlays -->
<FullscreenPlayer />
<QueuePanel />
<ModalHost />
<AudioPanel />
<AddToPlaylistMenu />
<TrackContextMenu />
<PlaylistEditMenu />
<PlaylistEditDialogs />
<HeroCoverOverlay />

{#if playerStore.lastError}
  <div class="pointer-events-none fixed inset-x-0 bottom-[124px] z-50 flex justify-center px-4">
    <div
      class="pointer-events-auto flex max-w-lg items-center gap-3 rounded-[var(--md-sys-shape-snackbar)] border px-4 py-2 text-xs font-medium shadow-xl"
      style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); border-color: var(--md-sys-color-error);"
      in:m3Toast={{ duration: 230, y: 16 }}
      out:m3Toast={{ duration: 160, y: 12 }}
      role="alert"
    >
      <Icon name="error" size={18} class="shrink-0" />
      <span class="min-w-0 flex-1">{playerStore.lastError}</span>
      <button
        type="button"
        class="-my-2 flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-error-container)_12%,transparent)]"
        onclick={() => playerStore.clearError()}
        aria-label="Скрыть ошибку"
      >
        <Icon name="close" size={16} />
      </button>
    </div>
  </div>
{/if}

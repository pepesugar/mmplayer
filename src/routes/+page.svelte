<script lang="ts">
  import Header from "$lib/components/layout/Header.svelte";
  import MiniPlayer from "$lib/components/layout/MiniPlayer.svelte";
  import Sidebar from "$lib/components/layout/Sidebar.svelte";
  import ModalHost from "$lib/components/modals/ModalHost.svelte";
  import AudioPanel from "$lib/components/player/AudioPanel.svelte";
  import FullscreenPlayer from "$lib/components/player/FullscreenPlayer.svelte";
  import AddToPlaylistMenu from "$lib/components/ui/AddToPlaylistMenu.svelte";
  import AlbumsView from "$lib/components/views/AlbumsView.svelte";
  import ArtistsView from "$lib/components/views/ArtistsView.svelte";
  import HomeView from "$lib/components/views/HomeView.svelte";
  import TracksView from "$lib/components/views/TracksView.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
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
        {/if}
      </main>
    </div>
  </div>

  <!-- Bottom Persistent MiniPlayer -->
  <MiniPlayer />
</div>

<!-- Overlays -->
<FullscreenPlayer />
<ModalHost />
<AudioPanel />
<AddToPlaylistMenu />

{#if playerStore.lastError}
  <div
    class="fixed bottom-24 left-1/2 z-50 flex max-w-lg -translate-x-1/2 items-center gap-3 rounded-2xl border px-4 py-2.5 text-xs font-medium shadow-xl"
    style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); border-color: var(--md-sys-color-error);"
    role="alert"
  >
    <Icon name="error" size={18} class="shrink-0" />
    <span class="min-w-0 flex-1">{playerStore.lastError}</span>
    <button
      type="button"
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/15"
      onclick={() => playerStore.clearError()}
      aria-label="Скрыть ошибку"
    >
      <Icon name="close" size={16} />
    </button>
  </div>
{/if}

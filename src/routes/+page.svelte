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
  import { libraryStore } from "$lib/stores/library.svelte";
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden">
  <!-- Main Workspace: Sidebar + Content -->
  <div class="flex min-h-0 flex-1 overflow-hidden">
    <Sidebar />

    <div class="flex min-w-0 flex-1 flex-col overflow-hidden">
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

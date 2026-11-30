<script lang="ts">
  import "../app.css";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { themeStore } from "$lib/stores/theme.svelte";
  import { hydrateSettingsFromBackend } from "$lib/utils/settingsActions";
  import type { Snippet } from "svelte";

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  $effect(() => {
    const cleanupTheme = themeStore.init();
    void hydrateSettingsFromBackend();
    void libraryStore.init();
    void playerStore.init();
    return () => {
      cleanupTheme();
      libraryStore.destroy();
      playerStore.destroy();
    };
  });

  $effect(() => {
    const track = playerStore.currentTrack;
    if (!track) return;
    void themeStore.setSeedFromCover(
      track.albumCoverUrl,
      track.albumAccentColor
    );
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      if (playlistMenuStore.isOpen) {
        playlistMenuStore.close();
      } else if (playerStore.audioPanelOpen) {
        playerStore.closeAudioPanel();
      } else if (playerStore.queueOpen) {
        playerStore.closeQueue();
      } else if (modalStore.isOpen) {
        modalStore.close();
      } else if (playerStore.fullscreenOpen) {
        playerStore.closeFullscreen();
      }
      return;
    }

    const target = event.target as HTMLElement | null;
    const isInput =
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable);

    if (event.code === "Space" && !isInput) {
      event.preventDefault();
      playerStore.togglePlayPause();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{@render children()}

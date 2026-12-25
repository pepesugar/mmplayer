<script lang="ts">
  import "../app.css";
  import { dspStore } from "$lib/stores/dsp.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { playlistEditStore } from "$lib/stores/playlistEdit.svelte";
  import { themeStore } from "$lib/stores/theme.svelte";
  import {
    shouldAllowNativeContextMenu,
    trackMenuStore,
  } from "$lib/stores/trackMenu.svelte";
  import { initAutoScrollbars } from "$lib/utils/autoScrollbars";
  import type { Snippet } from "svelte";

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  $effect(() => {
    const cleanupTheme = themeStore.init();
    const cleanupScrollbars = initAutoScrollbars();
    void dspStore.init();
    void libraryStore.init();
    void playerStore.init();
    return () => {
      cleanupTheme();
      cleanupScrollbars();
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
      if (playlistEditStore.editor !== null) {
        playlistEditStore.closeEditor();
      } else if (playlistEditStore.confirmDeleteFor !== null) {
        playlistEditStore.closeDelete();
      } else if (trackMenuStore.isOpen) {
        trackMenuStore.close();
      } else if (playlistMenuStore.isOpen) {
        playlistMenuStore.close();
      } else if (playerStore.audioPanelOpen) {
        playerStore.closeAudioPanel();
      } else if (playerStore.queueOpen) {
        playerStore.closeQueue();
      } else if (modalStore.isOpen) {
        modalStore.close();
      } else if (playerStore.osFullscreen) {
        void playerStore.exitOsFullscreen();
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

    if (event.key === "F11" && playerStore.fullscreenOpen && !isInput) {
      event.preventDefault();
      void playerStore.toggleOsFullscreen();
      return;
    }

    if (event.code === "Space" && !isInput) {
      event.preventDefault();
      playerStore.togglePlayPause();
    }
  }

  function handleContextMenu(event: MouseEvent) {
    if (!shouldAllowNativeContextMenu(event.target)) {
      event.preventDefault();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} oncontextmenu={handleContextMenu} />

{@render children()}

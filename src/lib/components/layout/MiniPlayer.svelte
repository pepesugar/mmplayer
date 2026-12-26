<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import type { ArtistRef } from "$lib/types";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { formatDuration } from "$lib/utils/format";
  import { coverFallback } from "$lib/utils/coverFallback";

  const HERO_KEY = "player:fullscreen";
  let coverBtnEl = $state<HTMLButtonElement | null>(null);

  const track = $derived(playerStore.currentTrack);
  const coverHidden = $derived(heroStore.isCoverHidden(HERO_KEY));
  // Library metadata may miss duration (0): fall back to the backend-reported one.
  const durationMs = $derived(
    (track?.durationMs ?? 0) > 0
      ? (track?.durationMs ?? 0)
      : (playerStore.backendDurationMs ?? 0),
  );
  const progressPct = $derived(
    durationMs > 0 ? Math.min(100, (playerStore.positionMs / durationMs) * 100) : 0
  );
  const volumePct = $derived(Math.round(playerStore.effectiveVolume * 100));

  function openFullscreenWithHero() {
    if (!track) return;
    heroStore.captureSource(HERO_KEY, coverBtnEl, {
      coverUrl: track.albumCoverUrl,
      placeholderIcon: "album",
      circular: false,
      alt: track.albumTitle,
    });
    playerStore.openFullscreen();
  }

  let detachScrubListeners: (() => void) | null = null;

  function detachScrub() {
    detachScrubListeners?.();
    detachScrubListeners = null;
  }

  $effect(() => {
    return () => {
      if (detachScrubListeners) {
        detachScrub();
        playerStore.cancelScrub();
      }
    };
  });

  function handleSeekStart(event: PointerEvent) {
    if (event.button !== 0 || !track) return;
    const input = event.currentTarget as HTMLInputElement;
    detachScrub();
    playerStore.beginScrub();

    const finish = () => {
      detachScrub();
      playerStore.commitScrub(Number(input.value));
    };
    const cancel = () => {
      detachScrub();
      playerStore.cancelScrub();
    };
    window.addEventListener("pointerup", finish, { once: true });
    window.addEventListener("pointercancel", cancel, { once: true });
    window.addEventListener("blur", cancel, { once: true });
    detachScrubListeners = () => {
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("blur", cancel);
    };
  }

  function handleSeekInput(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    if (playerStore.isScrubbing) {
      playerStore.previewScrub(val);
    } else {
      playerStore.seek(val);
    }
  }

  function handleSeekChange(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    if (playerStore.isScrubbing) {
      detachScrub();
      playerStore.commitScrub(val);
    }
  }

  function handleVolume(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    playerStore.setVolume(val);
  }

  function openArtistRef(artist: ArtistRef) {
    modalStore.openArtist(artist.id, "tracks");
  }
</script>

<footer
  class="grid h-[112px] shrink-0 grid-cols-[minmax(220px,1fr)_minmax(340px,1.8fr)_minmax(280px,1fr)] items-center gap-5 border-t px-8"
  style="background-color: var(--md-sys-color-mini-player); border-color: var(--md-sys-color-mini-player-border);"
>
  <!-- Left Zone: Cover + Track/Artist info + Favorite + Playlist Add -->
  <div class="flex min-w-0 items-center gap-3">
    <button
      bind:this={coverBtnEl}
      data-hero-source={HERO_KEY}
      type="button"
      class="flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-[var(--md-sys-shape-corner-small)] border transition-transform hover:scale-[1.04] disabled:cursor-default"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface-variant); visibility: {coverHidden ? 'hidden' : 'visible'};"
      onclick={openFullscreenWithHero}
      disabled={!track}
      title={track ? "Открыть полноэкранный плеер" : "Ничего не воспроизводится"}
      aria-label="Открыть полноэкранный плеер"
    >
      {#if track?.albumCoverUrl}
        <img src={track.albumCoverUrl} alt={track.albumTitle} class="h-full w-full object-cover" use:coverFallback={track.albumTitle} />
      {:else}
        <Icon name="person" size={24} />
      {/if}
    </button>

    <div class="min-w-0 flex-1">
      <button
        type="button"
        class="block max-w-full truncate text-left text-base font-bold leading-snug hover:underline disabled:no-underline"
        style="color: var(--md-sys-color-on-surface);"
        onclick={openFullscreenWithHero}
        disabled={!track}
        title={track ? track.title : undefined}
      >
        {track ? track.title : "без названия"}
      </button>
      {#if track}
        <ArtistLinks
          artists={track.artists}
          fallback={track.artistName}
          onSelect={openArtistRef}
          class="mt-0.5 max-w-full text-sm"
        />
      {:else}
        <div class="mt-0.5 block max-w-full truncate text-left text-sm" style="color: var(--md-sys-color-on-surface-variant);">неизвестен</div>
      {/if}
    </div>

    <div class="flex shrink-0 items-center gap-1">
      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
        style="color: {track?.isFavorite
          ? 'var(--md-sys-color-primary)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => track && libraryStore.toggleTrackFavorite(track.id)}
        disabled={!track}
        title="Избранное"
        aria-label="Добавить в избранное"
      >
        <Icon name="favorite" filled={Boolean(track?.isFavorite)} size={22} />
      </button>

      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
        style="color: var(--md-sys-color-on-surface-variant);"
        onclick={(e) => track && playlistMenuStore.open(track.id, e)}
        disabled={!track}
        title="Добавить в плейлист"
        aria-label="Добавить в плейлист"
      >
        <Icon name="playlist_add" size={22} />
      </button>
    </div>
  </div>

  <!-- Center Zone: Transport controls + full-width progress bar -->
  <div class="flex w-full flex-col items-center gap-2">
    <div class="flex items-center gap-3">
      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: {playerStore.shuffle
          ? 'var(--md-sys-color-primary)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => playerStore.toggleShuffle()}
        title="Вперемешку"
        aria-label="Вперемешку"
      >
        <Icon name="shuffle" size={21} />
      </button>

      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: var(--md-sys-color-on-surface);"
        onclick={() => playerStore.previous()}
        title="Предыдущий трек"
        aria-label="Предыдущий трек"
      >
        <Icon name="skip_previous" filled size={26} />
      </button>

      <button
        type="button"
        class="flex h-12 items-center justify-center rounded-[var(--md-sys-shape-fab)] px-8 shadow-md transition-transform hover:scale-105 active:scale-95"
        style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
        onclick={() => playerStore.togglePlayPause()}
        title={playerStore.isPlaying ? "Пауза" : "Воспроизвести"}
        aria-label={playerStore.isPlaying ? "Пауза" : "Воспроизвести"}
      >
        <Icon name={playerStore.isPlaying ? "pause" : "play_arrow"} filled size={28} />
      </button>

      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: var(--md-sys-color-on-surface);"
        onclick={() => playerStore.next()}
        title="Следующий трек"
        aria-label="Следующий трек"
      >
        <Icon name="skip_next" filled size={26} />
      </button>

      <button
        type="button"
        class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: {playerStore.repeatMode !== 'off'
          ? 'var(--md-sys-color-primary)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => playerStore.cycleRepeatMode()}
        title="Повтор"
        aria-label="Режим повтора"
      >
        <Icon name={playerStore.repeatMode === "one" ? "repeat_one" : "repeat"} size={21} />
      </button>
    </div>

    <div class="flex w-full items-center gap-3">
      <span
        class="tabular-nums w-11 text-right text-xs"
        style="color: var(--md-sys-color-on-surface-variant);"
      >
        {formatDuration(playerStore.positionMs)}
      </span>
      <input
        type="range"
        min="0"
        max={durationMs || 1}
        value={playerStore.positionMs}
        onpointerdown={handleSeekStart}
        oninput={handleSeekInput}
        onchange={handleSeekChange}
        disabled={!track}
        class="m3-slider flex-1"
        style="--slider-pct: {progressPct}%;"
        aria-label="Позиция воспроизведения"
      />
      <span
        class="tabular-nums w-11 text-xs"
        style="color: var(--md-sys-color-on-surface-variant);"
      >
        {formatDuration(durationMs)}
      </span>
    </div>
  </div>

  <!-- Right Zone: Queue + Volume + Audio Panel / EQ + Borderless Fullscreen button -->
  <div class="flex items-center justify-end gap-2">
    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
      style="background-color: {playerStore.queueOpen
        ? 'var(--md-sys-color-secondary-container)'
        : 'transparent'}; color: {playerStore.queueOpen
        ? 'var(--md-sys-color-on-secondary-container)'
        : 'var(--md-sys-color-on-surface-variant)'};"
      onclick={() => playerStore.toggleQueue()}
      title="Очередь воспроизведения"
      aria-label="Открыть очередь воспроизведения"
    >
      <Icon name="queue_music" size={22} />
    </button>

    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => playerStore.toggleMute()}
      title="Громкость"
      aria-label={playerStore.isMuted ? "Включить звук" : "Отключить звук"}
    >
      <Icon
        name={playerStore.effectiveVolume === 0
          ? "volume_off"
          : playerStore.effectiveVolume < 0.5
            ? "volume_down"
            : "volume_up"}
        size={21}
      />
    </button>

    <input
      type="range"
      min="0"
      max="1"
      step="0.01"
      value={playerStore.effectiveVolume}
      oninput={handleVolume}
      class="m3-slider w-24"
      style="--slider-pct: {volumePct}%;"
      aria-label="Громкость"
    />

    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
      style="background-color: {playerStore.audioPanelOpen
        ? 'var(--md-sys-color-secondary-container)'
        : 'transparent'}; color: {playerStore.audioPanelOpen
        ? 'var(--md-sys-color-on-secondary-container)'
        : 'var(--md-sys-color-on-surface-variant)'};"
      onclick={() => playerStore.toggleAudioPanel()}
      title="Аудио панель (эквалайзер и DSP)"
      aria-label="Открыть аудио панель"
    >
      <Icon name="tune" size={22} />
    </button>

    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => playerStore.enterOsFullscreen()}
      disabled={!track}
      title="Безрамочный полноэкранный режим (F11)"
      aria-label="Включить безрамочный полноэкранный режим"
    >
      <Icon name="fullscreen" size={23} />
    </button>
  </div>
</footer>

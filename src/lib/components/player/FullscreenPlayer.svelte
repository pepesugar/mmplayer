<script lang="ts">
  import { fade, fly } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import type { ArtistRef } from "$lib/types";
  import { heroStore } from "$lib/stores/hero.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { themeStore } from "$lib/stores/theme.svelte";
  import {
    findActiveLyricIndex,
    formatAudioMetadata,
    formatDuration,
  } from "$lib/utils/format";
  import { coverFallback } from "$lib/utils/coverFallback";
  import { isRealAlbumCoverUrl } from "$lib/theme/coverAccent";
  import {
    m3CoverSlide,
    m3EmphasizedEase,
    prefersReducedMotion,
  } from "$lib/utils/motion";
  import {
    getAdjacentTrackIds,
    resolveTrackTransition,
    type TrackTransitionSpec,
  } from "$lib/utils/trackTransition";

  const HERO_KEY = "player:fullscreen";

  const track = $derived(playerStore.currentTrack);
  const coverHidden = $derived(heroStore.isTargetHidden(HERO_KEY));
  const lyrics = $derived(playerStore.currentLyrics);
  const isBorderless = $derived(playerStore.osFullscreen);
  const ambientColors = $derived(themeStore.ambientPalette);
  const ambientEnabled = $derived(themeStore.ambientBackground);

  const audioMetadataText = $derived.by(() => {
    if (!track) return "";
    const info =
      playerStore.currentAudioInfo?.trackId === track.id
        ? playerStore.currentAudioInfo
        : null;
    return formatAudioMetadata({
      codec: info?.codec ?? track.format,
      bitDepth: info?.bitDepth ?? track.bitDepth,
      sampleRate: info?.sampleRate ?? track.sampleRate,
      bitrateKbps: info?.bitrateKbps ?? track.bitrateKbps,
      channels: info?.channels ?? track.channels,
    });
  });

  function bindHeroTarget(node: HTMLElement) {
    const cleanup = heroStore.registerTarget(HERO_KEY, node, {
      coverUrl: track?.albumCoverUrl ?? null,
      placeholderIcon: "album",
      circular: false,
      alt: track?.albumTitle ?? "",
    });
    return { destroy: cleanup };
  }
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

  const activeLineIndex = $derived(
    lyrics && lyrics.isSynced
      ? findActiveLyricIndex(lyrics.lines, playerStore.positionMs)
      : -1
  );

  let lyricsContainer = $state<HTMLDivElement | null>(null);
  let lastScrolledIndex = -1;

  // Отслеживаем предыдущий трек и очередь до обновления DOM, чтобы in:/out:
  // переходы обложки всегда получали точное направление слайда и не срабатывали
  // при открытии/закрытии полноэкранного плеера (где работает Hero-полёт)
  // или при переключении оконный <-> безрамочный режим.
  let wasFullscreenOpen = false;
  let prevIsBorderless = false;
  let prevTrackId: number | null = null;
  let prevQueueIndex = -1;
  let prevQueueIds: number[] = [];
  let coverTransition = $state<TrackTransitionSpec>({
    mode: "none",
    direction: 1,
  });
  const preloadedCoverUrls = new Set<string>();

  $effect.pre(() => {
    const isOpen = playerStore.fullscreenOpen;
    const borderless = isBorderless;
    const currentId = track?.id ?? null;
    const nextQueueIndex = playerStore.queueIndex;
    const nextQueueIds = playerStore.queueIds;
    const repeatMode = playerStore.repeatMode;

    if (!isOpen || currentId === null) {
      wasFullscreenOpen = false;
      prevIsBorderless = borderless;
      prevTrackId = null;
      prevQueueIndex = -1;
      prevQueueIds = [];
      coverTransition = { mode: "none", direction: 1 };
      return;
    }

    if (!wasFullscreenOpen) {
      wasFullscreenOpen = true;
      prevIsBorderless = borderless;
      prevTrackId = currentId;
      prevQueueIndex = nextQueueIndex;
      prevQueueIds = [...nextQueueIds];
      coverTransition = { mode: "none", direction: 1 };
      return;
    }

    if (borderless !== prevIsBorderless) {
      prevIsBorderless = borderless;
      prevTrackId = currentId;
      prevQueueIndex = nextQueueIndex;
      prevQueueIds = [...nextQueueIds];
      coverTransition = { mode: "none", direction: 1 };
      return;
    }

    if (currentId !== prevTrackId) {
      const stepHint = playerStore.consumeStepHint();
      coverTransition =
        heroStore.activeFlight !== null
          ? { mode: "none", direction: 1 }
          : resolveTrackTransition({
              prevTrackId,
              nextTrackId: currentId,
              prevQueueIndex,
              nextQueueIndex,
              prevQueueIds,
              nextQueueIds,
              repeatMode,
              stepHint,
              reducedMotion: prefersReducedMotion(),
            });
      prevTrackId = currentId;
      prevQueueIndex = nextQueueIndex;
      prevQueueIds = [...nextQueueIds];
    } else if (nextQueueIndex !== prevQueueIndex || nextQueueIds !== prevQueueIds) {
      prevQueueIndex = nextQueueIndex;
      prevQueueIds = [...nextQueueIds];
    }
  });

  // Прогрев обложек соседних треков (prev/next) в декодере браузера, чтобы при
  // слайде текстура въезжала без пустого кадра.
  $effect(() => {
    if (!playerStore.fullscreenOpen || typeof Image === "undefined") return;
    const { prevId, nextId } = getAdjacentTrackIds(
      playerStore.queueIds,
      playerStore.queueIndex,
      playerStore.repeatMode
    );
    for (const id of [nextId, prevId]) {
      if (id === null) continue;
      const url = libraryStore.getTrackById(id)?.albumCoverUrl;
      if (!isRealAlbumCoverUrl(url) || preloadedCoverUrls.has(url)) continue;
      if (preloadedCoverUrls.size >= 32) {
        const oldest = preloadedCoverUrls.values().next().value;
        if (oldest !== undefined) preloadedCoverUrls.delete(oldest);
      }
      preloadedCoverUrls.add(url);
      const img = new Image();
      img.decoding = "async";
      img.src = url;
    }
  });

  // Сброс: при (пере)открытии плеера, смене режима или текста нужно снова прокрутить к активной строке.
  $effect(() => {
    if (playerStore.fullscreenOpen && playerStore.lyricsVisible) {
      void isBorderless;
      lastScrolledIndex = -1;
    }
  });

  $effect(() => {
    if (
      !playerStore.fullscreenOpen ||
      !playerStore.lyricsVisible ||
      activeLineIndex < 0 ||
      activeLineIndex === lastScrolledIndex ||
      !lyricsContainer
    ) {
      return;
    }
    lastScrolledIndex = activeLineIndex;
    const activeEl = lyricsContainer.querySelector<HTMLElement>(
      `[data-lyric-index="${activeLineIndex}"]`
    );
    activeEl?.scrollIntoView({
      behavior: playerStore.isScrubbing ? "auto" : "smooth",
      block: "center",
    });
  });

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

  function openArtistRef(artist: ArtistRef) {
    playerStore.closeFullscreen();
    modalStore.openArtist(artist.id, "tracks");
  }

  function handleSeekStart(event: PointerEvent) {
    if (event.button !== 0) return;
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
</script>

{#if playerStore.fullscreenOpen && track}
  <section
    class="fullscreen-shell fixed inset-0 z-30 flex flex-col overflow-hidden"
    class:fullscreen-shell--static={!ambientEnabled}
    style="--ambient-1: {ambientColors[0]}; --ambient-2: {ambientColors[1]}; --ambient-3: {ambientColors[2]};"
    in:fade={{ duration: 260 }}
    out:fade={{ duration: 200 }}
    aria-label={isBorderless ? "Безрамочный полноэкранный плеер" : "Полноэкранный плеер"}
  >
    <!-- Living 3-Color Cover Ambient Layer (GPU-composited) -->
    {#if ambientEnabled}
      <div class="ambient-stage pointer-events-none absolute inset-0 overflow-hidden" aria-hidden="true">
        <div class="ambient-orb ambient-orb--1"></div>
        <div class="ambient-orb ambient-orb--2"></div>
        <div class="ambient-orb ambient-orb--3"></div>
        <div class="ambient-vignette"></div>
      </div>
    {/if}

    {#if isBorderless}
      <!-- ================================================================ -->
      <!-- BORDERLESS OS FULLSCREEN MODE (макет fullscreen-player.png)      -->
      <!-- ================================================================ -->

      <!-- Top Bar: centered collapse chevron + top-right [A] lyrics toggle -->
      <div
        class="relative z-10 grid shrink-0 grid-cols-[1fr_auto_1fr] items-center px-10 pb-2 pt-5"
        in:fly={{ y: -10, duration: 240, easing: m3EmphasizedEase }}
      >
        <div></div>

        <button
          type="button"
          class="flex h-10 w-12 items-center justify-center rounded-[var(--md-sys-shape-pill)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
          style="color: var(--md-sys-color-on-surface-variant);"
          onclick={() => playerStore.closeFullscreen()}
          title="Свернуть плеер (Esc — выйти из безрамочного режима)"
          aria-label="Свернуть плеер"
        >
          <Icon name="keyboard_arrow_down" size={28} />
        </button>

        <div class="flex items-center justify-end">
          <button
            type="button"
            class="flex h-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] px-4 text-sm font-semibold tracking-tight transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="background-color: {playerStore.lyricsVisible
              ? 'var(--md-sys-color-secondary-container)'
              : 'color-mix(in srgb, var(--md-sys-color-surface-container-high) 80%, transparent)'}; color: {playerStore.lyricsVisible
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => playerStore.toggleLyricsVisibility()}
            title={playerStore.lyricsVisible ? "Скрыть текст песни" : "Показать текст песни"}
            aria-label="Переключить отображение текста песни"
            aria-pressed={playerStore.lyricsVisible}
          >
            Тт
          </button>
        </div>
      </div>

      <!-- Main Full-Viewport Workspace: Cover left + Center-Aligned Lyrics right -->
      <div class="relative z-10 min-h-0 flex-1 overflow-hidden px-16">
        <div class="relative flex h-full w-full items-center">
          <!-- Left Column: Cover + Audio Metadata -->
          <div
            class="flex h-full w-1/2 shrink-0 flex-col items-center justify-center gap-5 transition-transform duration-350"
            style="transform: translateX({playerStore.lyricsVisible ? '0%' : '50%'}); transition-timing-function: cubic-bezier(0.2, 0, 0, 1);"
          >
            <div
              use:bindHeroTarget
              class="cover-frame relative overflow-hidden rounded-[var(--md-sys-shape-dialog)] border"
              style="width: min(56vh, 43vw); aspect-ratio: 1 / 1; background-color: var(--md-sys-color-surface-container-high); border-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 85%, transparent); visibility: {coverHidden ? 'hidden' : 'visible'};"
            >
              {#key track.id}
                <div
                  class="absolute inset-0 h-full w-full will-change-transform"
                  in:m3CoverSlide={{
                    mode: coverTransition.mode,
                    direction: coverTransition.direction,
                    phase: "in",
                  }}
                  out:m3CoverSlide={{
                    mode: coverTransition.mode,
                    direction: coverTransition.direction,
                    phase: "out",
                  }}
                >
                  {#if track.albumCoverUrl}
                    <img
                      src={track.albumCoverUrl}
                      alt={track.albumTitle}
                      decoding="sync"
                      loading="eager"
                      class="h-full w-full object-cover"
                      use:coverFallback={track.albumTitle}
                    />
                  {:else}
                    <div class="flex h-full w-full items-center justify-center opacity-50">
                      <Icon name="album" size={120} />
                    </div>
                  {/if}
                </div>
              {/key}
            </div>

            {#if audioMetadataText}
              <p
                class="tabular-nums text-center text-sm font-medium tracking-wide"
                style="color: var(--md-sys-color-on-surface-variant);"
              >
                {audioMetadataText}
              </p>
            {/if}
          </div>

          <!-- Right Column: Center-Aligned Lyrics with Harmonoid-style blur on inactive lines -->
          {#if playerStore.lyricsVisible}
            <div
              bind:this={lyricsContainer}
              class="lyrics-mask absolute inset-y-0 right-0 flex w-1/2 min-h-0 flex-col overflow-y-auto px-8 py-16"
              in:fade={{ duration: 240, delay: 70 }}
              out:fade={{ duration: 150 }}
            >
              {#if lyrics && lyrics.lines.length > 0}
                <div class="my-auto flex flex-col items-center gap-5 text-center">
                  {#each lyrics.lines as line, idx (idx)}
                    {@const isCurrent = idx === activeLineIndex}
                    {#if lyrics.isSynced && line.timeMs !== null}
                      <button
                        type="button"
                        data-lyric-index={idx}
                        class="lyric-line lyric-line--centered origin-center text-center font-bold transition-all duration-300"
                        class:lyric-line--active={isCurrent}
                        class:lyric-line--inactive={!isCurrent}
                        onclick={() => playerStore.seek(line.timeMs!)}
                      >
                        {line.text}
                      </button>
                    {:else}
                      <p
                        class="text-center font-bold"
                        style="font-size: clamp(1.4rem, 2vw, 1.95rem); line-height: 1.45; color: var(--md-sys-color-on-surface); opacity: 0.88;"
                      >
                        {line.text}
                      </p>
                    {/if}
                  {/each}
                </div>
              {:else}
                <div class="m-auto flex flex-col items-center justify-center gap-3 text-center">
                  <div
                    class="flex h-16 w-16 items-center justify-center rounded-[var(--md-sys-shape-fab)]"
                    style="background-color: color-mix(in srgb, var(--md-sys-color-surface-container-high) 65%, transparent); color: var(--md-sys-color-on-surface-variant);"
                  >
                    <Icon name="lyrics" size={42} />
                  </div>
                  <p
                    class="text-[length:var(--md-sys-typescale-headline-small)] font-bold tracking-tight"
                    style="color: var(--md-sys-color-on-surface); opacity: 0.85;"
                  >
                    Текст песни не найден
                  </p>
                  <p
                    class="max-w-md text-sm"
                    style="color: var(--md-sys-color-on-surface-variant); opacity: 0.75;"
                  >
                    Добавьте файл .lrc рядом с треком или встроенные теги SYLT / USLT
                  </p>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </div>

      <!-- Borderless Floating Bottom Control Bar (макет fullscreen-player.png) -->
      <div
        class="borderless-bar relative z-10 grid shrink-0 grid-cols-[minmax(240px,1fr)_minmax(440px,2fr)_minmax(240px,1fr)] items-center gap-6 px-10 pb-6 pt-4"
        in:fly={{ y: 16, duration: 260, easing: m3EmphasizedEase }}
      >
        <!-- Left Zone: Title/Artists + Info + Favorite + Playlist Add -->
        <div class="flex min-w-0 items-center gap-3">
          <div class="min-w-0">
            <div
              class="truncate text-base font-bold leading-snug"
              style="color: var(--md-sys-color-on-surface);"
              title={track.title}
            >
              {track.title}
            </div>
            <ArtistLinks
              artists={track.artists}
              fallback={track.artistName}
              onSelect={openArtistRef}
              class="mt-0.5 max-w-full text-sm"
            />
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={() => track && modalStore.openTrackInfo(track.id)}
              title="Свойства трека"
              aria-label="Свойства трека"
            >
              <Icon name="info" size={21} />
            </button>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: {track.isFavorite
                ? 'var(--md-sys-color-primary)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => libraryStore.toggleTrackFavorite(track.id)}
              title="Избранное"
              aria-label="Добавить в избранное"
            >
              <Icon name="favorite" filled={track.isFavorite} size={22} />
            </button>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={(e) => playlistMenuStore.open(track.id, e)}
              title="Добавить в плейлист"
              aria-label="Добавить в плейлист"
            >
              <Icon name="playlist_add" size={22} />
            </button>
          </div>
        </div>

        <!-- Center Zone: Transport controls above wide progress slider -->
        <div class="flex w-full flex-col items-center gap-2">
          <div class="flex items-center gap-3">
            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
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
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: var(--md-sys-color-on-surface);"
              onclick={() => playerStore.previous()}
              title="Предыдущий трек"
              aria-label="Предыдущий трек"
            >
              <Icon name="skip_previous" filled size={27} />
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
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: var(--md-sys-color-on-surface);"
              onclick={() => playerStore.next()}
              title="Следующий трек"
              aria-label="Следующий трек"
            >
              <Icon name="skip_next" filled size={27} />
            </button>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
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
              class="tabular-nums w-11 text-right text-xs font-medium"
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
              class="m3-slider flex-1"
              style="--slider-pct: {progressPct}%;"
              aria-label="Позиция воспроизведения"
            />
            <span
              class="tabular-nums w-11 text-xs font-medium"
              style="color: var(--md-sys-color-on-surface-variant);"
            >
              {formatDuration(durationMs)}
            </span>
          </div>
        </div>

        <!-- Right Zone: Queue + Hover Vertical Volume + Audio Panel (exit via Esc / F11) -->
        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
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

          <!-- Hover Vertical Volume Slider (click icon = Mute/Unmute) -->
          <div class="volume-hover-group relative flex items-center justify-center">
            <div class="volume-popover pointer-events-none absolute bottom-full left-1/2 pb-2.5 opacity-0 transition-all duration-150">
              <div
                class="flex flex-col items-center gap-2 rounded-[var(--md-sys-shape-fab)] border px-2.5 py-3 shadow-2xl"
                style="background-color: color-mix(in srgb, var(--md-sys-color-surface-container-high) 92%, transparent); border-color: var(--md-sys-color-outline-variant); backdrop-filter: blur(14px);"
              >
                <span
                  class="tabular-nums text-[11px] font-semibold"
                  style="color: var(--md-sys-color-on-surface-variant);"
                >
                  {volumePct}%
                </span>
                <div class="relative flex h-28 w-8 items-center justify-center">
                  <input
                    type="range"
                    min="0"
                    max="1"
                    step="0.01"
                    value={playerStore.effectiveVolume}
                    oninput={handleVolume}
                    class="m3-slider h-4 w-28 shrink-0 -rotate-90"
                    style="--slider-pct: {volumePct}%;"
                    aria-label="Громкость"
                  />
                </div>
              </div>
            </div>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={() => playerStore.toggleMute()}
              title={playerStore.isMuted ? "Включить звук" : "Отключить звук"}
              aria-label={playerStore.isMuted ? "Включить звук" : "Отключить звук"}
            >
              <Icon
                name={playerStore.effectiveVolume === 0
                  ? "volume_off"
                  : playerStore.effectiveVolume < 0.5
                    ? "volume_down"
                    : "volume_up"}
                size={22}
              />
            </button>
          </div>

          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_10%,transparent)]"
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
        </div>
      </div>
    {:else}
      <!-- ================================================================ -->
      <!-- WINDOWED FULLSCREEN PLAYER (прежний вид + кнопка безрамочного)   -->
      <!-- ================================================================ -->

      <!-- Top Header: Top-right controls (Тт + info + collapse) -->
      <div
        class="relative z-10 flex shrink-0 items-center justify-end gap-2 px-10 pb-2 pt-5"
        in:fly={{ y: -12, duration: 260, delay: 40, easing: m3EmphasizedEase }}
      >
        <button
          type="button"
          class="flex h-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] px-4 text-sm font-semibold tracking-tight transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          style="background-color: {playerStore.lyricsVisible
            ? 'var(--md-sys-color-secondary-container)'
            : 'color-mix(in srgb, var(--md-sys-color-surface-container-high) 80%, transparent)'}; color: {playerStore.lyricsVisible
            ? 'var(--md-sys-color-on-secondary-container)'
            : 'var(--md-sys-color-on-surface-variant)'};"
          onclick={() => playerStore.toggleLyricsVisibility()}
          title={playerStore.lyricsVisible ? "Скрыть текст песни" : "Показать текст песни"}
          aria-label="Переключить отображение текста песни"
          aria-pressed={playerStore.lyricsVisible}
        >
          Тт
        </button>

        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
          style="background-color: color-mix(in srgb, var(--md-sys-color-surface-container-high) 80%, transparent); color: var(--md-sys-color-on-surface-variant);"
          onclick={() => track && modalStore.openTrackInfo(track.id)}
          disabled={!track}
          title="Свойства трека"
          aria-label="Свойства трека"
        >
          <Icon name="info" size={22} />
        </button>

        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          style="background-color: color-mix(in srgb, var(--md-sys-color-surface-container-high) 80%, transparent); color: var(--md-sys-color-on-surface-variant);"
          onclick={() => playerStore.closeFullscreen()}
          title="Свернуть плеер (Esc)"
          aria-label="Свернуть плеер"
        >
          <Icon name="keyboard_arrow_down" size={26} />
        </button>
      </div>

      <!-- Main Full-Viewport Workspace -->
      <div class="relative z-10 min-h-0 flex-1 overflow-hidden px-16">
        <div class="relative flex h-full w-full items-center">
          <!-- Left Column: Viewport-scaled Album Cover + Audio Metadata -->
          <div
            class="flex h-full w-1/2 shrink-0 flex-col items-center justify-center gap-4 transition-transform duration-350"
            style="transform: translateX({playerStore.lyricsVisible ? '0%' : '50%'}); transition-timing-function: cubic-bezier(0.2, 0, 0, 1);"
          >
            <div
              use:bindHeroTarget
              class="cover-frame relative overflow-hidden rounded-[var(--md-sys-shape-dialog)] border"
              style="width: min(52vh, 42vw); aspect-ratio: 1 / 1; background-color: var(--md-sys-color-surface-container-high); border-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 70%, transparent); visibility: {coverHidden ? 'hidden' : 'visible'};"
            >
              {#key track.id}
                <div
                  class="absolute inset-0 h-full w-full will-change-transform"
                  in:m3CoverSlide={{
                    mode: coverTransition.mode,
                    direction: coverTransition.direction,
                    phase: "in",
                  }}
                  out:m3CoverSlide={{
                    mode: coverTransition.mode,
                    direction: coverTransition.direction,
                    phase: "out",
                  }}
                >
                  {#if track.albumCoverUrl}
                    <img
                      src={track.albumCoverUrl}
                      alt={track.albumTitle}
                      decoding="sync"
                      loading="eager"
                      class="h-full w-full object-cover"
                      use:coverFallback={track.albumTitle}
                    />
                  {:else}
                    <div class="flex h-full w-full items-center justify-center opacity-50">
                      <Icon name="album" size={112} />
                    </div>
                  {/if}
                </div>
              {/key}
            </div>

            {#if audioMetadataText}
              <p
                class="tabular-nums text-center text-sm font-medium tracking-wide"
                style="color: var(--md-sys-color-on-surface-variant); opacity: 0.88;"
              >
                {audioMetadataText}
              </p>
            {/if}
          </div>

          <!-- Right Column: Large Left-Aligned Lyrics with Edge Mask -->
          {#if playerStore.lyricsVisible}
            <div
              bind:this={lyricsContainer}
              class="lyrics-mask absolute inset-y-0 right-0 flex w-1/2 min-h-0 flex-col overflow-y-auto py-16 pl-8 pr-6"
              in:fade={{ duration: 240, delay: 70 }}
              out:fade={{ duration: 150 }}
            >
              {#if lyrics && lyrics.lines.length > 0}
                <div class="my-auto flex flex-col gap-5 text-left">
                  {#each lyrics.lines as line, idx (idx)}
                    {@const isCurrent = idx === activeLineIndex}
                    {#if lyrics.isSynced && line.timeMs !== null}
                      <button
                        type="button"
                        data-lyric-index={idx}
                        class="origin-left text-left font-bold transition-all duration-200 hover:opacity-85"
                        style="font-size: clamp(1.5rem, 2.1vw, 2rem); line-height: 1.4; color: var(--md-sys-color-on-surface); opacity: {isCurrent
                          ? 1
                          : 0.6}; transform: scale({isCurrent ? 1.02 : 1});"
                        onclick={() => playerStore.seek(line.timeMs!)}
                      >
                        {line.text}
                      </button>
                    {:else}
                      <p
                        class="text-left font-bold"
                        style="font-size: clamp(1.5rem, 2.1vw, 2rem); line-height: 1.4; color: var(--md-sys-color-on-surface); opacity: 0.85;"
                      >
                        {line.text}
                      </p>
                    {/if}
                  {/each}
                </div>
              {:else}
                <div class="m-auto flex flex-col items-center justify-center gap-3 text-center">
                  <div
                    class="flex h-16 w-16 items-center justify-center rounded-[var(--md-sys-shape-fab)]"
                    style="background-color: color-mix(in srgb, var(--md-sys-color-surface-container-high) 70%, transparent); color: var(--md-sys-color-on-surface-variant);"
                  >
                    <Icon name="lyrics" size={42} />
                  </div>
                  <p
                    class="text-[length:var(--md-sys-typescale-headline-small)] font-bold tracking-tight"
                    style="color: var(--md-sys-color-on-surface); opacity: 0.85;"
                  >
                    Текст песни не найден
                  </p>
                  <p
                    class="max-w-md text-sm"
                    style="color: var(--md-sys-color-on-surface-variant); opacity: 0.75;"
                  >
                    Добавьте файл .lrc рядом с треком или встроенные теги SYLT / USLT
                  </p>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </div>

      <!-- Wide 3-Zone Bottom Control Bar -->
      <div
        class="fullscreen-bar relative z-10 grid shrink-0 grid-cols-[minmax(240px,1fr)_minmax(420px,2fr)_minmax(260px,1fr)] items-center gap-6 border-t"
        style="padding: 1.25rem 2.5rem; backdrop-filter: blur(12px);"
        in:fly={{ y: 20, duration: 280, delay: 40, easing: m3EmphasizedEase }}
      >
        <!-- Left Zone: Track title, clickable artist, favorite + playlist_add -->
        <div class="flex min-w-0 items-center gap-3">
          <div class="min-w-0 flex-1">
            <div
              class="truncate text-base font-bold leading-snug"
              style="color: var(--md-sys-color-on-surface);"
              title={track.title}
            >
              {track.title}
            </div>
            <ArtistLinks
              artists={track.artists}
              fallback={track.artistName}
              onSelect={openArtistRef}
              class="mt-0.5 max-w-full text-sm"
            />
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="color: {track.isFavorite
                ? 'var(--md-sys-color-primary)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => libraryStore.toggleTrackFavorite(track.id)}
              title="Избранное"
              aria-label="Добавить в избранное"
            >
              <Icon name="favorite" filled={track.isFavorite} size={22} />
            </button>

            <button
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={(e) => playlistMenuStore.open(track.id, e)}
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
            aria-label="Отключить звук"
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
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: var(--md-sys-color-on-surface-variant);"
            onclick={() => playerStore.enterOsFullscreen()}
            title="Безрамочный полноэкранный режим (F11)"
            aria-label="Включить безрамочный полноэкранный режим"
          >
            <Icon name="fullscreen" size={23} />
          </button>
        </div>
      </div>
    {/if}
  </section>
{/if}

<style>
  .fullscreen-shell {
    background-color: var(--md-sys-color-surface);
  }

  .fullscreen-shell--static {
    background: radial-gradient(
      circle at 24% 38%,
      color-mix(
        in srgb,
        var(--md-sys-color-primary-container) 58%,
        var(--md-sys-color-surface)
      ) 0%,
      var(--md-sys-color-surface) 72%
    );
  }

  :global([data-theme="oled"]) .fullscreen-shell {
    background-color: #000000;
  }

  :global([data-theme="oled"]) .fullscreen-shell--static {
    background: #000000;
  }

  /* ── Living 3-color ambient stage (GPU transform-only drift) ───────── */
  .ambient-orb {
    position: absolute;
    border-radius: 9999px;
    filter: blur(110px);
    will-change: transform;
    transition: background-color 900ms ease;
    opacity: 0.44;
  }

  .ambient-orb--1 {
    width: 62vmax;
    height: 62vmax;
    left: -12vmax;
    top: -10vmax;
    background-color: var(--ambient-1);
    animation: ambient-drift-1 22s ease-in-out infinite alternate;
  }

  .ambient-orb--2 {
    width: 58vmax;
    height: 58vmax;
    right: -14vmax;
    top: 8vmax;
    background-color: var(--ambient-2);
    opacity: 0.36;
    animation: ambient-drift-2 27s ease-in-out infinite alternate;
  }

  .ambient-orb--3 {
    width: 54vmax;
    height: 54vmax;
    left: 24vmax;
    bottom: -20vmax;
    background-color: var(--ambient-3);
    opacity: 0.34;
    animation: ambient-drift-3 31s ease-in-out infinite alternate;
  }

  .ambient-vignette {
    position: absolute;
    inset: 0;
    background: radial-gradient(
      ellipse at 50% 45%,
      transparent 28%,
      color-mix(in srgb, var(--md-sys-color-surface) 72%, transparent) 100%
    );
  }

  /* OLED: глубокое бархатное свечение поверх настоящего чёрного #000000 */
  :global([data-theme="oled"]) .ambient-orb--1 {
    opacity: 0.38;
  }
  :global([data-theme="oled"]) .ambient-orb--2 {
    opacity: 0.30;
  }
  :global([data-theme="oled"]) .ambient-orb--3 {
    opacity: 0.28;
  }
  :global([data-theme="oled"]) .ambient-vignette {
    background: radial-gradient(
      ellipse at 42% 45%,
      rgba(0, 0, 0, 0.14) 15%,
      rgba(0, 0, 0, 0.78) 82%,
      #000000 100%
    );
  }

  /* Light: деликатная пастельная дымка с высоким контрастом тёмного текста */
  :global([data-theme="light"]) .ambient-orb--1 {
    opacity: 0.22;
  }
  :global([data-theme="light"]) .ambient-orb--2 {
    opacity: 0.18;
  }
  :global([data-theme="light"]) .ambient-orb--3 {
    opacity: 0.16;
  }

  @keyframes ambient-drift-1 {
    0% {
      transform: translate3d(0, 0, 0) scale(1);
    }
    50% {
      transform: translate3d(10vmax, 6vmax, 0) scale(1.12);
    }
    100% {
      transform: translate3d(4vmax, 12vmax, 0) scale(0.96);
    }
  }

  @keyframes ambient-drift-2 {
    0% {
      transform: translate3d(0, 0, 0) scale(1);
    }
    50% {
      transform: translate3d(-11vmax, 7vmax, 0) scale(1.08);
    }
    100% {
      transform: translate3d(-5vmax, -8vmax, 0) scale(0.94);
    }
  }

  @keyframes ambient-drift-3 {
    0% {
      transform: translate3d(0, 0, 0) scale(1);
    }
    50% {
      transform: translate3d(-8vmax, -9vmax, 0) scale(1.14);
    }
    100% {
      transform: translate3d(9vmax, -4vmax, 0) scale(0.98);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ambient-orb {
      animation: none !important;
      transition: none !important;
    }
  }

  /* ── Cover frame ambient shadow ────────────────────────────────────── */
  .cover-frame {
    position: relative;
    overflow: hidden;
    isolation: isolate;
    box-shadow:
      0 28px 72px rgba(0, 0, 0, 0.48),
      0 10px 32px color-mix(in srgb, var(--ambient-1) 24%, rgba(0, 0, 0, 0.32));
    transition: box-shadow 700ms ease;
  }

  /* ── Borderless center-aligned lyrics (Harmonoid-style soft blur) ──── */
  .lyric-line--centered {
    font-size: clamp(1.35rem, 2vw, 1.95rem);
    line-height: 1.45;
    color: var(--md-sys-color-on-surface);
  }

  .lyric-line--active {
    opacity: 1;
    filter: blur(0px);
    transform: scale(1.04);
  }

  :global([data-theme="oled"]) .lyric-line--active {
    text-shadow: 0 0 22px rgba(255, 255, 255, 0.22);
  }

  .lyric-line--inactive {
    opacity: 0.42;
    filter: blur(0.65px);
    transform: scale(0.98);
  }

  .lyric-line--inactive:hover {
    opacity: 0.82;
    filter: blur(0px);
  }

  /* ── Bottom bars ───────────────────────────────────────────────────── */
  .borderless-bar {
    background: linear-gradient(
      to top,
      color-mix(in srgb, var(--md-sys-color-surface) 62%, transparent) 0%,
      transparent 100%
    );
  }

  :global([data-theme="oled"]) .borderless-bar {
    background: linear-gradient(
      to top,
      rgba(0, 0, 0, 0.72) 0%,
      transparent 100%
    );
  }

  .fullscreen-bar {
    background-color: color-mix(
      in srgb,
      var(--md-sys-color-surface-container-low) 84%,
      transparent
    );
    border-color: color-mix(
      in srgb,
      var(--md-sys-color-outline-variant) 65%,
      transparent
    );
  }

  :global([data-theme="oled"]) .fullscreen-bar {
    background-color: color-mix(in srgb, var(--md-sys-color-mini-player) 86%, transparent);
    border-color: var(--md-sys-color-mini-player-border);
  }

  /* ── Hover vertical volume slider popover ──────────────────────────── */
  .volume-hover-group:hover .volume-popover,
  .volume-hover-group:focus-within .volume-popover {
    opacity: 1;
    pointer-events: auto;
    transform: translate(-50%, 0);
  }

  .volume-popover {
    transform: translate(-50%, 6px);
  }

  .lyrics-mask {
    -webkit-mask-image: linear-gradient(
      to bottom,
      transparent,
      black 12%,
      black 88%,
      transparent
    );
    mask-image: linear-gradient(
      to bottom,
      transparent,
      black 12%,
      black 88%,
      transparent
    );
  }
</style>

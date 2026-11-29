<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { findActiveLyricIndex, formatDuration } from "$lib/utils/format";

  const track = $derived(playerStore.currentTrack);
  const lyrics = $derived(playerStore.currentLyrics);
  const durationMs = $derived(track?.durationMs ?? 0);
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
    activeEl?.scrollIntoView({ behavior: "smooth", block: "center" });
  });

  function openArtistFromFullscreen() {
    if (!track) return;
    playerStore.closeFullscreen();
    modalStore.openArtist(track.artistId, "tracks");
  }

  function handleSeek(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    playerStore.seek(val);
  }

  function handleVolume(event: Event) {
    const val = Number((event.currentTarget as HTMLInputElement).value);
    playerStore.setVolume(val);
  }
</script>

{#if playerStore.fullscreenOpen && track}
  <section
    class="fixed inset-0 z-30 flex flex-col overflow-hidden"
    style="background: radial-gradient(circle at 22% 28%, color-mix(in srgb, var(--md-sys-color-primary-container) 55%, var(--md-sys-color-surface)) 0%, var(--md-sys-color-surface) 70%);"
    aria-label="Полноэкранный плеер"
  >
    <!-- Top bar: collapse button -->
    <div class="flex shrink-0 items-center justify-center py-3">
      <button
        type="button"
        class="flex h-10 w-16 items-center justify-center rounded-full transition-colors hover:bg-white/10"
        style="color: var(--md-sys-color-on-surface-variant);"
        onclick={() => playerStore.closeFullscreen()}
        title="Свернуть плеер (Esc)"
        aria-label="Свернуть плеер"
      >
        <Icon name="keyboard_arrow_down" size={30} />
      </button>
    </div>

    <!-- Center: Cover & Lyrics -->
    <div class="relative flex min-h-0 flex-1 items-center justify-center px-10 py-4">
      <div
        class="grid h-full w-full max-w-5xl items-center gap-10"
        class:lg:grid-cols-2={playerStore.lyricsVisible}
        class:grid-cols-1={!playerStore.lyricsVisible}
      >
        <!-- Left column: Large Cover + Track Info + Like/Playlist -->
        <div
          class="mx-auto flex w-full max-w-[380px] flex-col"
          class:items-center={!playerStore.lyricsVisible}
        >
          <div
            class="aspect-square w-full overflow-hidden rounded-[28px] border shadow-2xl"
            style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
          >
            {#if track.albumCoverUrl}
              <img src={track.albumCoverUrl} alt={track.albumTitle} class="h-full w-full object-cover" />
            {:else}
              <div class="flex h-full w-full items-center justify-center opacity-50">
                <Icon name="album" size={88} />
              </div>
            {/if}
          </div>

          <div class="mt-5 flex w-full items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <h2
                class="truncate text-xl font-semibold leading-tight"
                style="color: var(--md-sys-color-on-surface);"
                title={track.title}
              >
                {track.title}
              </h2>
              <button
                type="button"
                class="mt-1 block max-w-full truncate text-sm hover:underline"
                style="color: var(--md-sys-color-on-surface-variant);"
                onclick={openArtistFromFullscreen}
              >
                {track.artistName}
              </button>
            </div>

            <div class="flex shrink-0 items-center gap-1">
              <button
                type="button"
                class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
                style="color: {track.isFavorite
                  ? 'var(--md-sys-color-primary)'
                  : 'var(--md-sys-color-on-surface-variant)'};"
                onclick={() => libraryStore.toggleTrackFavorite(track.id)}
                aria-label="Избранное"
              >
                <Icon name="favorite" filled={track.isFavorite} size={23} />
              </button>

              <button
                type="button"
                class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
                style="color: var(--md-sys-color-on-surface-variant);"
                onclick={(e) => playlistMenuStore.open(track.id, e)}
                aria-label="Добавить в плейлист"
              >
                <Icon name="playlist_add" size={23} />
              </button>
            </div>
          </div>
        </div>

        <!-- Right column: Lyrics -->
        {#if playerStore.lyricsVisible}
          <div
            bind:this={lyricsContainer}
            class="flex h-full max-h-[58vh] flex-col overflow-y-auto px-4 py-8 text-center"
          >
            {#if lyrics && lyrics.lines.length > 0}
              <div class="my-auto space-y-4">
                {#each lyrics.lines as line, idx (idx)}
                  {@const isCurrent = idx === activeLineIndex}
                  {#if lyrics.isSynced && line.timeMs !== null}
                    <button
                      type="button"
                      data-lyric-index={idx}
                      class="block w-full rounded-xl px-3 py-1.5 text-center transition-all duration-200 hover:bg-white/6"
                      class:text-xl={isCurrent}
                      class:font-semibold={isCurrent}
                      class:text-base={!isCurrent}
                      style="color: {isCurrent
                        ? 'var(--md-sys-color-on-surface)'
                        : 'var(--md-sys-color-on-surface-variant)'}; opacity: {isCurrent ? 1 : 0.55};"
                      onclick={() => playerStore.seek(line.timeMs!)}
                    >
                      {line.text}
                    </button>
                  {:else}
                    <p
                      class="px-3 py-1 text-base leading-relaxed"
                      style="color: var(--md-sys-color-on-surface-variant);"
                    >
                      {line.text}
                    </p>
                  {/if}
                {/each}
              </div>
            {:else}
              <div class="m-auto flex flex-col items-center gap-2 opacity-60">
                <Icon name="lyrics" size={40} />
                <p class="text-sm">Текст песни не найден</p>
                <p class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                  Поддерживаются файлы .lrc и встроенные теги SYLT / USLT
                </p>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <!-- Toggle Lyrics Button (bottom-right of center) -->
      <button
        type="button"
        class="absolute bottom-4 right-8 flex h-10 w-10 items-center justify-center rounded-full transition-colors"
        style="background-color: {playerStore.lyricsVisible
          ? 'var(--md-sys-color-secondary-container)'
          : 'var(--md-sys-color-surface-container-high)'}; color: {playerStore.lyricsVisible
          ? 'var(--md-sys-color-on-secondary-container)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => playerStore.toggleLyricsVisibility()}
        title={playerStore.lyricsVisible ? "Скрыть текст песни" : "Показать текст песни"}
        aria-label="Переключить отображение текста"
      >
        <Icon name="text_fields" size={20} />
      </button>
    </div>

    <!-- Bottom Controls -->
    <div class="shrink-0 px-8 pb-6 pt-2">
      <!-- Timeline -->
      <div class="mx-auto mb-3 flex max-w-5xl items-center gap-3">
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
          oninput={handleSeek}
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

      <!-- Playback buttons + Volume & Audio Panel -->
      <div class="mx-auto grid max-w-5xl grid-cols-[1fr_auto_1fr] items-center gap-4">
        <div></div>

        <div class="flex items-center gap-3">
          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="color: {playerStore.shuffle
              ? 'var(--md-sys-color-primary)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => playerStore.toggleShuffle()}
            aria-label="Вперемешку"
          >
            <Icon name="shuffle" size={22} />
          </button>

          <button
            type="button"
            class="flex h-11 w-11 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="color: var(--md-sys-color-on-surface);"
            onclick={() => playerStore.previous()}
            aria-label="Предыдущий трек"
          >
            <Icon name="skip_previous" filled size={26} />
          </button>

          <button
            type="button"
            class="flex h-14 w-14 items-center justify-center rounded-full shadow-lg transition-transform hover:scale-105 active:scale-95"
            style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
            onclick={() => playerStore.togglePlayPause()}
            aria-label={playerStore.isPlaying ? "Пауза" : "Воспроизвести"}
          >
            <Icon name={playerStore.isPlaying ? "pause" : "play_arrow"} filled size={30} />
          </button>

          <button
            type="button"
            class="flex h-11 w-11 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="color: var(--md-sys-color-on-surface);"
            onclick={() => playerStore.next()}
            aria-label="Следующий трек"
          >
            <Icon name="skip_next" filled size={26} />
          </button>

          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="color: {playerStore.repeatMode !== 'off'
              ? 'var(--md-sys-color-primary)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => playerStore.cycleRepeatMode()}
            aria-label="Режим повтора"
          >
            <Icon name={playerStore.repeatMode === "one" ? "repeat_one" : "repeat"} size={22} />
          </button>
        </div>

        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            class="flex h-9 w-9 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="color: var(--md-sys-color-on-surface-variant);"
            onclick={() => playerStore.toggleMute()}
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
            class="flex h-9 w-9 items-center justify-center rounded-full transition-colors hover:bg-white/10"
            style="background-color: {playerStore.audioPanelOpen
              ? 'var(--md-sys-color-secondary-container)'
              : 'transparent'}; color: {playerStore.audioPanelOpen
              ? 'var(--md-sys-color-on-secondary-container)'
              : 'var(--md-sys-color-on-surface-variant)'};"
            onclick={() => playerStore.toggleAudioPanel()}
            title="Аудио панель"
            aria-label="Аудио панель"
          >
            <Icon name="tune" size={21} />
          </button>
        </div>
      </div>
    </div>
  </section>
{/if}

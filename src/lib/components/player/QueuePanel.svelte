<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import ArtistLinks from "$lib/components/ui/ArtistLinks.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import { trackMenuStore } from "$lib/stores/trackMenu.svelte";
  import type { Track, ArtistRef } from "$lib/types";
  import { coverFallback } from "$lib/utils/coverFallback";
  import { formatDuration } from "$lib/utils/format";
  import { m3Modal } from "$lib/utils/motion";
  import { trapTab } from "$lib/utils/focusA11y";
  import { titleMarquee } from "$lib/utils/titleOverflow";
  import {
    computeAutoScrollDelta,
    computeInsertIndexFromRects,
    computeInsertLineY,
    computeQueueWindow,
    DRAG_THRESHOLD_PX,
    formatQueueDurationRu,
    formatTrackCountRu,
    QUEUE_ROW_HEIGHT,
    resolveDropTargetIndex,
    type RowVerticalBounds,
  } from "$lib/utils/queueDnd";

  interface QueueRowEntry {
    localIndex: number;
    queueIndex: number;
    trackId: number;
    track: Track | null;
    section: "history" | "current" | "upcoming";
  }

  interface DragState {
    pointerId: number;
    fromQueueIndex: number;
    title: string;
    coverUrl: string | null;
    startX: number;
    startY: number;
    pointerX: number;
    pointerY: number;
    active: boolean;
    insertLocalIndex: number;
    insertLineY: number;
  }

  let scrollEl = $state<HTMLDivElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let drag = $state<DragState | null>(null);
  let autoScrollRaf: number | null = null;
  let queueDialogEl = $state<HTMLDivElement | null>(null);

  // При открытии очереди фокус переносится внутрь диалога (a11y).
  $effect(() => {
    if (playerStore.queueOpen) {
      queueMicrotask(() => queueDialogEl?.focus());
    }
  });

  const totalCount = $derived(playerStore.queueIds.length);

  const queueWindow = $derived(
    computeQueueWindow(totalCount, playerStore.queueIndex)
  );

  const sections = $derived.by(() => {
    const ids = playerStore.queueIds;
    const currentIdx = playerStore.queueIndex;
    const history: QueueRowEntry[] = [];
    let current: QueueRowEntry | null = null;
    const upcoming: QueueRowEntry[] = [];
    let durationMs = 0;

    for (let qIdx = queueWindow.start; qIdx < queueWindow.end; qIdx += 1) {
      const trackId = ids[qIdx];
      const track = libraryStore.getTrackById(trackId) ?? null;
      if (track) durationMs += track.durationMs;

      const localIndex = qIdx - queueWindow.start;
      if (currentIdx >= 0 && qIdx < currentIdx) {
        history.push({ localIndex, queueIndex: qIdx, trackId, track, section: "history" });
      } else if (qIdx === currentIdx) {
        current = { localIndex, queueIndex: qIdx, trackId, track, section: "current" };
      } else {
        upcoming.push({ localIndex, queueIndex: qIdx, trackId, track, section: "upcoming" });
      }
    }

    return {
      history,
      current,
      upcoming,
      visibleCount: queueWindow.end - queueWindow.start,
      visibleDurationMs: durationMs,
    };
  });

  const showInsertLine = $derived(
    drag !== null &&
      drag.active &&
      resolveDropTargetIndex(
        drag.fromQueueIndex,
        queueWindow.start + drag.insertLocalIndex,
        totalCount
      ) !== null
  );

  $effect(() => {
    if (!playerStore.queueOpen) {
      cancelDrag();
    }
  });

  function readRowBounds(): RowVerticalBounds[] {
    if (!scrollEl) return [];
    const nodes = scrollEl.querySelectorAll<HTMLElement>("[data-queue-row]");
    const bounds: RowVerticalBounds[] = [];
    for (const node of nodes) {
      const rect = node.getBoundingClientRect();
      bounds.push({ top: rect.top, bottom: rect.bottom });
    }
    return bounds;
  }

  function updateDragInsertion(clientY: number): void {
    if (!drag || !listEl) return;
    const listRect = listEl.getBoundingClientRect();
    const bounds = readRowBounds();
    const localInsert = computeInsertIndexFromRects(clientY, bounds);
    drag.insertLocalIndex = localInsert;
    drag.insertLineY = computeInsertLineY(localInsert, bounds, listRect.top, 0);
  }

  function stopAutoScroll(): void {
    if (autoScrollRaf !== null) {
      cancelAnimationFrame(autoScrollRaf);
      autoScrollRaf = null;
    }
  }

  function runAutoScroll(): void {
    if (!drag || !drag.active || !scrollEl) {
      stopAutoScroll();
      return;
    }
    const rect = scrollEl.getBoundingClientRect();
    const delta = computeAutoScrollDelta(drag.pointerY, rect.top, rect.bottom);
    if (delta !== 0) {
      scrollEl.scrollTop += delta;
      updateDragInsertion(drag.pointerY);
      autoScrollRaf = requestAnimationFrame(runAutoScroll);
    } else {
      stopAutoScroll();
    }
  }

  function releaseCapture(pointerId: number): void {
    if (scrollEl && scrollEl.hasPointerCapture(pointerId)) {
      try {
        scrollEl.releasePointerCapture(pointerId);
      } catch {
        // ignore if pointer already released
      }
    }
  }

  function cancelDrag(): void {
    stopAutoScroll();
    if (drag) {
      releaseCapture(drag.pointerId);
    }
    drag = null;
  }

  function commitDrag(): void {
    if (!drag) return;
    const current = drag;
    stopAutoScroll();
    releaseCapture(current.pointerId);
    drag = null;

    if (!current.active) return;

    const targetIndex = resolveDropTargetIndex(
      current.fromQueueIndex,
      queueWindow.start + current.insertLocalIndex,
      totalCount
    );
    if (targetIndex !== null) {
      playerStore.moveQueueItem(current.fromQueueIndex, targetIndex);
    }
  }

  function handleRowPointerDown(event: PointerEvent, entry: QueueRowEntry): void {
    if (event.button !== 0 || sections.visibleCount <= 1) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest("button, a, input")) return;

    // Prevent WebView2 / Chromium from starting native text selection or HTML5 drag
    event.preventDefault();

    drag = {
      pointerId: event.pointerId,
      fromQueueIndex: entry.queueIndex,
      title: entry.track?.title ?? `Трек #${entry.trackId}`,
      coverUrl: entry.track?.albumCoverUrl ?? null,
      startX: event.clientX,
      startY: event.clientY,
      pointerX: event.clientX,
      pointerY: event.clientY,
      active: false,
      insertLocalIndex: entry.localIndex,
      insertLineY: 0,
    };
  }

  function handleWindowPointerMove(event: PointerEvent): void {
    if (!drag || !scrollEl) return;

    if ((event.buttons & 1) === 0) {
      commitDrag();
      return;
    }

    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;

    if (!drag.active) {
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
      drag.active = true;
      try {
        scrollEl.setPointerCapture(drag.pointerId);
      } catch {
        // fallback to window listeners if capture is unavailable
      }
    }

    event.preventDefault();
    drag.pointerX = event.clientX;
    drag.pointerY = event.clientY;
    updateDragInsertion(event.clientY);

    const rect = scrollEl.getBoundingClientRect();
    const delta = computeAutoScrollDelta(event.clientY, rect.top, rect.bottom);
    if (delta !== 0 && autoScrollRaf === null) {
      autoScrollRaf = requestAnimationFrame(runAutoScroll);
    } else if (delta === 0) {
      stopAutoScroll();
    }
  }

  function handleWindowPointerUp(): void {
    commitDrag();
  }

  function handleWindowKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && drag?.active) {
      event.stopPropagation();
      cancelDrag();
    }
  }

  function openArtist(artistId: number): void {
    playerStore.closeQueue();
    if (playerStore.fullscreenOpen) {
      playerStore.closeFullscreen();
    }
    modalStore.openArtist(artistId, "tracks");
  }

  function openArtistRef(artist: ArtistRef): void {
    openArtist(artist.id);
  }
</script>

{#snippet queueRow(entry: QueueRowEntry)}
  {@const idx = entry.queueIndex}
  {@const track = entry.track}
  {@const isCurrent = entry.section === "current"}
  {@const isHistory = entry.section === "history"}
  {@const isDragged = drag?.active === true && drag.fromQueueIndex === idx}

  <div
    data-queue-row={idx}
    class="queue-row group grid grid-cols-[36px_44px_minmax(0,1.4fr)_minmax(110px,0.75fr)_52px_68px_34px] items-center gap-3 rounded-[var(--md-sys-shape-card)] px-2 transition-colors duration-100 hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
    style="height: {QUEUE_ROW_HEIGHT}px; background-color: {isCurrent
      ? 'color-mix(in srgb, var(--md-sys-color-primary-container) 34%, transparent)'
      : ''}; opacity: {isDragged ? 0.3 : 1}; cursor: {drag?.active ? 'grabbing' : 'grab'};"
    onpointerdown={(e) => handleRowPointerDown(e, entry)}
    ondblclick={() => playerStore.playQueueIndex(idx)}
    oncontextmenu={(e) => {
      if (!track) return;
      trackMenuStore.openAtCursor(
        {
          track,
          onPlay: () => playerStore.playQueueIndex(idx),
        },
        e
      );
    }}
    role="listitem"
  >
    <!-- 1. Track index -->
    <span
      class="tabular-nums text-right text-xs font-medium"
      style="color: {isCurrent
        ? 'var(--md-sys-color-primary)'
        : 'var(--md-sys-color-on-surface-variant)'};"
    >
      {entry.localIndex + 1}.
    </span>

    <!-- 2. Cover with play / active overlay -->
    <button
      type="button"
      class="relative flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-[var(--md-sys-shape-corner-extra-small)] border"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 65%, transparent); color: var(--md-sys-color-on-surface-variant);"
      onclick={() =>
        isCurrent
          ? playerStore.togglePlayPause()
          : playerStore.playQueueIndex(idx)}
      title={isCurrent
        ? playerStore.isPlaying
          ? "Пауза"
          : "Продолжить"
        : "Воспроизвести"}
      aria-label={isCurrent
        ? playerStore.isPlaying
          ? "Пауза"
          : "Продолжить"
        : `Воспроизвести ${track?.title ?? ""}`}
    >
      {#if track?.albumCoverUrl}
        <img
          src={track.albumCoverUrl}
          alt={track.albumTitle}
          class="h-full w-full object-cover"
          decoding="async"
          draggable="false"
          use:coverFallback={track.albumTitle}
        />
      {:else}
        <Icon name="music_note" size={18} />
      {/if}

      {#if isCurrent}
        <span
          class="absolute inset-0 flex items-center justify-center"
          style="background-color: color-mix(in srgb, var(--md-sys-color-primary) 55%, rgba(0,0,0,0.45)); color: var(--md-sys-color-on-primary);"
        >
          <Icon
            name={playerStore.isPlaying ? "pause" : "play_arrow"}
            filled
            size={20}
          />
        </span>
      {:else}
        <span
          class="absolute inset-0 flex items-center justify-center bg-black/55 text-white opacity-0 transition-opacity duration-100 group-hover:opacity-100"
        >
          <Icon name="play_arrow" filled size={20} />
        </span>
      {/if}
    </button>

    <!-- 3. Track Title -->
    <div class="min-w-0">
      <div
        class="min-w-0 overflow-hidden whitespace-nowrap"
        use:titleMarquee
        style="color: {isCurrent
          ? 'var(--md-sys-color-primary)'
          : isHistory
            ? 'var(--md-sys-color-on-surface-variant)'
            : 'var(--md-sys-color-on-surface)'};"
        title={track?.title ?? `Трек #${entry.trackId}`}
      >
        <span class="title-marquee text-sm font-medium">{track?.title ?? `Трек #${entry.trackId}`}</span>
      </div>
    </div>

    <!-- 4. Artist -->
    <div class="min-w-0">
      {#if track}
        <ArtistLinks
          artists={track.artists}
          fallback={track.artistName}
          onSelect={openArtistRef}
          class="max-w-full text-xs"
        />
      {/if}
    </div>

    <!-- 5. Duration (left of favorite & menu) -->
    <span
      class="tabular-nums text-right text-xs font-medium"
      style="color: {isCurrent
        ? 'var(--md-sys-color-primary)'
        : 'var(--md-sys-color-on-surface-variant)'};"
    >
      {track ? formatDuration(track.durationMs) : "—"}
    </span>

    <!-- 6. Quick actions (favorite + playlist menu) -->
    <div class="flex items-center justify-end gap-1">
      {#if track}
        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-opacity duration-100 hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] {track.isFavorite
            ? 'opacity-100'
            : 'opacity-0 group-hover:opacity-100'}"
          style="color: {track.isFavorite
            ? 'var(--md-sys-color-primary)'
            : 'var(--md-sys-color-on-surface-variant)'};"
          onclick={() => libraryStore.toggleTrackFavorite(track.id)}
          title="Избранное"
          aria-label="Добавить в избранное"
        >
          <Icon name="favorite" filled={track.isFavorite} size={18} />
        </button>

        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-0 transition-opacity duration-100 hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] group-hover:opacity-100"
          style="color: var(--md-sys-color-on-surface-variant);"
          onclick={(e) =>
            trackMenuStore.openFromButton(
              {
                track,
                onPlay: () => playerStore.playQueueIndex(idx),
              },
              e
            )}
          title="Ещё"
          aria-label="Действия с треком"
        >
          <Icon name="more_horiz" size={18} />
        </button>
      {/if}
    </div>

    <!-- 7. Remove from queue -->
    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] opacity-65 transition-opacity duration-100 hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] hover:opacity-100"
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => playerStore.removeFromQueue(idx)}
      title="Удалить из очереди"
      aria-label="Удалить из очереди"
    >
      <Icon name="close" size={18} />
    </button>
  </div>
{/snippet}

<svelte:window
  onpointermove={handleWindowPointerMove}
  onpointerup={handleWindowPointerUp}
  onmouseup={handleWindowPointerUp}
  onpointercancel={cancelDrag}
  onblur={commitDrag}
  onkeydown={handleWindowKeydown}
/>

{#if playerStore.queueOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="queue-scrim fixed inset-0 z-40 flex items-center justify-center p-6"
    in:fade={{ duration: 180 }}
    out:fade={{ duration: 150 }}
    onclick={() => playerStore.closeQueue()}
  >
    <div
      class="queue-surface relative flex h-[min(78vh,660px)] w-[min(92vw,960px)] flex-col overflow-hidden rounded-[var(--md-sys-shape-dialog)] border shadow-2xl"
      in:m3Modal={{ duration: 240, startScale: 0.95, y: 12 }}
      out:m3Modal={{ duration: 160, startScale: 0.96, y: 8 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          // Во время перетаскивания Esc отменяет drag (см. handleWindowKeydown), очередь не закрываем.
          if (!drag?.active) {
            e.stopPropagation();
            playerStore.closeQueue();
          }
          return;
        }
        trapTab(e, queueDialogEl);
      }}
      bind:this={queueDialogEl}
      role="dialog"
      aria-modal="true"
      aria-label="Очередь воспроизведения"
      tabindex="-1"
    >
      <!-- Header -->
      <div
        class="flex shrink-0 items-center justify-between gap-4 border-b py-3 pl-6 pr-3"
        style="border-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 65%, transparent);"
      >
        <div class="flex min-w-0 items-baseline gap-2.5">
          <h2
            class="truncate text-base font-semibold tracking-tight"
            style="color: var(--md-sys-color-on-surface);"
          >
            Очередь воспроизведения
          </h2>
          {#if totalCount > 0}
            <span
              class="tabular-nums shrink-0 text-xs font-medium"
              style="color: var(--md-sys-color-on-surface-variant);"
            >
              · {formatTrackCountRu(totalCount)} · {formatQueueDurationRu(sections.visibleDurationMs)}
            </span>
          {/if}
        </div>

        <div class="flex shrink-0 items-center gap-2">
          {#if totalCount > 0}
            <button
              type="button"
              class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="color: var(--md-sys-color-on-surface-variant);"
              onclick={() => playerStore.clearQueue()}
              title="Очистить очередь"
              aria-label="Очистить очередь"
            >
              <Icon name="delete_sweep" size={18} />
              <span>Очистить</span>
            </button>
          {/if}

          <button
            type="button"
            class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);"
            onclick={() => playerStore.closeQueue()}
            title="Закрыть (Esc)"
            aria-label="Закрыть очередь"
          >
            <Icon name="close" size={20} />
          </button>
        </div>
      </div>

      <!-- Queue Window List (3 stable sections: History, Current, Upcoming) -->
      {#if sections.visibleCount === 0}
        <div class="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <div
            class="flex h-14 w-14 items-center justify-center rounded-[var(--md-sys-shape-fab)]"
            style="background-color: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface-variant);"
          >
            <Icon name="queue_music" size={34} />
          </div>
          <p
            class="text-base font-semibold"
            style="color: var(--md-sys-color-on-surface);"
          >
            Очередь пуста
          </p>
          <p
            class="max-w-sm text-xs"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            Запустите любой трек, альбом или плейлист — здесь появятся 3 последних и до 20 следующих треков
          </p>
        </div>
      {:else}
        <div
          bind:this={scrollEl}
          class="relative min-h-0 flex-1 select-none overflow-y-auto px-4 py-3"
          style={drag?.active ? "cursor: grabbing;" : ""}
          ondragstart={(e) => e.preventDefault()}
        >
          <div bind:this={listEl} class="relative flex flex-col">
            <!-- History Section (<= 3 tracks) -->
            {#if sections.history.length > 0}
              <div class="flex items-center gap-2.5 px-3 pb-1.5 pt-0.5">
                <span
                  class="text-[11px] font-semibold uppercase tracking-wider"
                  style="color: var(--md-sys-color-on-surface-variant); opacity: 0.7;"
                >
                  История
                </span>
                <div
                  class="h-px flex-1"
                  style="background-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 55%, transparent);"
                ></div>
              </div>
              <div class="flex flex-col" role="list" aria-label="История">
                {#each sections.history as entry (entry.queueIndex)}
                  {@render queueRow(entry)}
                {/each}
              </div>
            {/if}

            <!-- Current Track Section -->
            {#if sections.current}
              <div
                class="flex items-center gap-2.5 px-3 pb-1.5 {sections.history.length > 0
                  ? 'pt-3'
                  : 'pt-0.5'}"
              >
                <span
                  class="text-[11px] font-semibold uppercase tracking-wider"
                  style="color: var(--md-sys-color-primary); opacity: 0.9;"
                >
                  Сейчас играет
                </span>
                <div
                  class="h-px flex-1"
                  style="background-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 55%, transparent);"
                ></div>
              </div>
              <div class="flex flex-col" role="list" aria-label="Сейчас играет">
                {@render queueRow(sections.current)}
              </div>
            {/if}

            <!-- Upcoming Section (<= 20 tracks) -->
            {#if sections.upcoming.length > 0}
              <div
                class="flex items-center gap-2.5 px-3 pb-1.5 {sections.history.length > 0 ||
                sections.current !== null
                  ? 'pt-3'
                  : 'pt-0.5'}"
              >
                <span
                  class="text-[11px] font-semibold uppercase tracking-wider"
                  style="color: var(--md-sys-color-on-surface-variant); opacity: 0.9;"
                >
                  Далее
                </span>
                <div
                  class="h-px flex-1"
                  style="background-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 55%, transparent);"
                ></div>
              </div>
              <div class="flex flex-col" role="list" aria-label="Далее">
                {#each sections.upcoming as entry (entry.queueIndex)}
                  {@render queueRow(entry)}
                {/each}
              </div>
            {/if}

            {#if queueWindow.hiddenAfter > 0}
              <div
                class="tabular-nums py-3 text-center text-xs"
                style="color: var(--md-sys-color-on-surface-variant); opacity: 0.72;"
              >
                Ещё {formatTrackCountRu(queueWindow.hiddenAfter)} далее в очереди
              </div>
            {/if}

            <!-- Insertion indicator line during drag -->
            {#if showInsertLine && drag}
              <div
                class="pointer-events-none absolute inset-x-2 z-20 flex items-center"
                style="top: {drag.insertLineY - 1}px;"
              >
                <span
                  class="h-2.5 w-2.5 -ml-1 shrink-0 rounded-full"
                  style="background-color: var(--md-sys-color-primary);"
                ></span>
                <div
                  class="h-[2px] flex-1 rounded-full"
                  style="background-color: var(--md-sys-color-primary); box-shadow: 0 0 10px color-mix(in srgb, var(--md-sys-color-primary) 70%, transparent);"
                ></div>
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>

  <!-- Floating drag ghost following cursor -->
  {#if drag?.active}
    <div
      class="pointer-events-none fixed z-50 flex max-w-[280px] items-center gap-2.5 rounded-[var(--md-sys-shape-card)] px-3 py-2 shadow-xl backdrop-blur-md"
      style="left: {drag.pointerX + 14}px; top: {drag.pointerY + 12}px; background-color: color-mix(in srgb, var(--md-sys-color-surface-container-highest) 88%, transparent); color: var(--md-sys-color-primary);"
    >
      {#if drag.coverUrl}
        <img
          src={drag.coverUrl}
          alt=""
          class="h-6 w-6 shrink-0 rounded-[var(--md-sys-shape-corner-extra-small)] object-cover"
          draggable="false"
        />
      {/if}
      <span class="truncate text-xs font-semibold">{drag.title}</span>
    </div>
  {/if}
{/if}

<style>
  .queue-scrim {
    background-color: color-mix(in srgb, var(--md-sys-color-scrim) 64%, transparent);
  }
  .queue-surface {
    background-color: var(--md-sys-color-surface-container);
    border-color: var(--md-sys-color-outline-variant);
  }
  :global([data-theme="oled"]) .queue-scrim {
    background-color: color-mix(in srgb, var(--md-sys-color-scrim) 78%, transparent);
  }
  :global([data-theme="oled"]) .queue-surface {
    border-color: rgba(255, 255, 255, 0.13);
  }
  .queue-row {
    contain: layout style paint;
  }
</style>

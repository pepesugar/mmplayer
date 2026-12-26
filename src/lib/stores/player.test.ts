import { describe, expect, it, vi } from "vitest";
import miniPlayerSource from "$lib/components/layout/MiniPlayer.svelte?raw";
import fullscreenPlayerSource from "$lib/components/player/FullscreenPlayer.svelte?raw";
import { api } from "$lib/api/client";
import { INITIAL_TRACKS } from "$lib/api/mockData";
import { PlayerStore } from "./player.svelte";

describe("PlayerStore.enqueueTrack", () => {
  it("starts playback when queue is empty and appends subsequent tracks", () => {
    const store = new PlayerStore();
    try {
      const [first, second] = INITIAL_TRACKS;

      store.enqueueTrack(first);
      expect(store.queueIds).toEqual([first.id]);
      expect(store.activeTrackId).toBe(first.id);
      expect(store.playbackState).toBe("playing");

      store.enqueueTrack(second);
      expect(store.queueIds).toEqual([first.id, second.id]);
      expect(store.activeTrackId).toBe(first.id);
    } finally {
      store.destroy();
    }
  });
});

describe("PlayerStore shuffle playback", () => {
  it("picks a random first track instead of always starting at index 0", () => {
    const store = new PlayerStore();
    try {
      const firstIds = new Set<number>();
      for (let i = 0; i < 15; i += 1) {
        store.playTracks(INITIAL_TRACKS, 0, { shuffle: true });
        if (store.activeTrackId !== null) {
          firstIds.add(store.activeTrackId);
        }
      }
      expect(store.shuffle).toBe(true);
      expect(firstIds.size).toBeGreaterThan(1);
    } finally {
      store.destroy();
    }
  });
});

describe("PlayerStore queue management", () => {
  it("applies QueueSnapshot and ignores stale revisions", () => {
    const store = new PlayerStore();
    try {
      store.applyQueueSnapshot({
        trackIds: [10, 20, 30],
        currentIndex: 1,
        shuffle: false,
        repeat: "all",
        revision: 5,
      });
      expect(store.queueIds).toEqual([10, 20, 30]);
      expect(store.queueIndex).toBe(1);
      expect(store.activeTrackId).toBe(20);
      expect(store.repeatMode).toBe("all");

      // Stale revision must be ignored
      store.applyQueueSnapshot({
        trackIds: [99],
        currentIndex: 0,
        shuffle: true,
        repeat: "off",
        revision: 4,
      });
      expect(store.queueIds).toEqual([10, 20, 30]);
      expect(store.queueIndex).toBe(1);
    } finally {
      store.destroy();
    }
  });

  it("moves active and non-active tracks while keeping currentIndex synced", () => {
    const store = new PlayerStore();
    try {
      const slice = INITIAL_TRACKS.slice(0, 5);
      store.playTracks(slice, 1); // active = slice[1] at index 1
      const activeId = slice[1].id;

      // Drag active track from index 1 down to index 3
      store.moveQueueItem(1, 3);
      expect(store.queueIndex).toBe(3);
      expect(store.queueIds[3]).toBe(activeId);
      expect(store.activeTrackId).toBe(activeId);

      // Drag upcoming track from index 4 above active (to index 1) -> active shifts to 4
      store.moveQueueItem(4, 1);
      expect(store.queueIndex).toBe(4);
      expect(store.queueIds[4]).toBe(activeId);

      // Drag history track from index 0 to index 4 -> active shifts back to 3
      store.moveQueueItem(0, 4);
      expect(store.queueIndex).toBe(3);
      expect(store.queueIds[3]).toBe(activeId);
    } finally {
      store.destroy();
    }
  });

  it("removes history, upcoming, and current tracks cleanly", () => {
    const store = new PlayerStore();
    try {
      const slice = INITIAL_TRACKS.slice(0, 4);
      store.playTracks(slice, 2); // active = slice[2] at index 2

      // Remove history item (index 0) -> active shifts to index 1
      store.removeFromQueue(0);
      expect(store.queueIds).toEqual([slice[1].id, slice[2].id, slice[3].id]);
      expect(store.queueIndex).toBe(1);
      expect(store.activeTrackId).toBe(slice[2].id);

      // Remove active item (index 1) -> advances to slice[3] at index 1
      store.removeFromQueue(1);
      expect(store.queueIds).toEqual([slice[1].id, slice[3].id]);
      expect(store.queueIndex).toBe(1);
      expect(store.activeTrackId).toBe(slice[3].id);

      // Clear queue
      store.clearQueue();
      expect(store.queueIds).toEqual([]);
      expect(store.queueIndex).toBe(-1);
      expect(store.playbackState).toBe("stopped");
    } finally {
      store.destroy();
    }
  });

  it("jumps to any queue index via playQueueIndex", () => {
    const store = new PlayerStore();
    try {
      const slice = INITIAL_TRACKS.slice(0, 4);
      store.playTracks(slice, 0);
      store.playQueueIndex(2);
      expect(store.queueIndex).toBe(2);
      expect(store.activeTrackId).toBe(slice[2].id);
      expect(store.playbackState).toBe("playing");
    } finally {
      store.destroy();
    }
  });

  it("restarts playback from 0 when toggling play after reaching end of single/album", () => {
    const store = new PlayerStore();
    try {
      const single = [INITIAL_TRACKS[0]];
      store.playTracks(single, 0);
      store.next(); // reaches end of queue with repeat=off -> stopped at durationMs
      expect(store.playbackState).toBe("stopped");
      expect(store.positionMs).toBe(single[0].durationMs);

      store.togglePlayPause();
      expect(store.playbackState).toBe("playing");
      expect(store.positionMs).toBe(0);
    } finally {
      store.destroy();
    }
  });

  it("records and consumes navigation step hints on next/previous and clears them on queue replace", () => {
    const store = new PlayerStore();
    try {
      const slice = INITIAL_TRACKS.slice(0, 4);
      store.playTracks(slice, 1);
      expect(store.lastStepHint).toBeNull();

      store.next();
      expect(store.lastStepHint?.direction).toBe(1);
      expect(store.consumeStepHint()?.direction).toBe(1);
      expect(store.lastStepHint).toBeNull();

      store.previous();
      expect(store.lastStepHint?.direction).toBe(-1);

      // Replacing the queue clears any leftover step hint
      store.playTracks(slice, 0);
      expect(store.lastStepHint).toBeNull();
    } finally {
      store.destroy();
    }
  });
});

describe("PlayerStore borderless OS fullscreen mode", () => {
  it("enters, toggles, exits OS fullscreen and always exits when collapsing fullscreen player", async () => {
    const spy = vi
      .spyOn(api, "setWindowFullscreen")
      .mockImplementation(async (enabled) => enabled);
    const store = new PlayerStore();
    try {
      store.playTracks([INITIAL_TRACKS[0]], 0);
      store.openFullscreen();
      expect(store.fullscreenOpen).toBe(true);
      expect(store.osFullscreen).toBe(false);

      await store.enterOsFullscreen();
      expect(store.osFullscreen).toBe(true);
      expect(spy).toHaveBeenCalledWith(true);

      await store.toggleOsFullscreen();
      expect(store.osFullscreen).toBe(false);
      expect(spy).toHaveBeenCalledWith(false);

      await store.toggleOsFullscreen();
      expect(store.osFullscreen).toBe(true);

      // Closing the fullscreen player must automatically exit OS fullscreen
      store.closeFullscreen();
      expect(store.fullscreenOpen).toBe(false);
      expect(store.osFullscreen).toBe(false);
      expect(spy).toHaveBeenLastCalledWith(false);
    } finally {
      spy.mockRestore();
      store.destroy();
    }
  });
});

describe("PlayerStore progress scrubbing & seek guard", () => {
  it("keeps scrubbed position locked against incoming playback-progress ticks until commit", () => {
    const store = new PlayerStore();
    try {
      const track = INITIAL_TRACKS[0];
      store.playTracks([track], 0);
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 34_000,
        durationMs: track.durationMs,
      }, 1_000);
      expect(store.positionMs).toBe(34_000);

      // Пользователь зажал ползунок и тянет к 1:24
      store.beginScrub();
      store.previewScrub(60_000);
      expect(store.positionMs).toBe(60_000);

      // Во время перетаскивания пришёл старый тик бэкенда — позиция не должна отпрыгивать
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 36_000,
        durationMs: track.durationMs,
      }, 1_100);
      expect(store.positionMs).toBe(60_000);

      store.previewScrub(84_000);
      expect(store.positionMs).toBe(84_000);

      // Отпускание фиксирует seek на 84_000 в t=1_200
      store.commitScrub(84_000, 1_200);
      expect(store.isScrubbing).toBe(false);
      expect(store.positionMs).toBe(84_000);

      // Устаревший тик сразу после seek (t=1_250, позиция 45_000) должен игнорироваться
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 45_000,
        durationMs: track.durationMs,
      }, 1_250);
      expect(store.positionMs).toBe(84_000);

      // Как только бэкенд подтвердил позицию около цели после окна стабилизации — синхронизация возобновляется
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 84_180,
        durationMs: track.durationMs,
      }, 1_400);
      expect(store.positionMs).toBe(84_180);
    } finally {
      store.destroy();
    }
  });

  it("releases seek guard after timeout even if backend lands outside match tolerance", () => {
    const store = new PlayerStore();
    try {
      const track = INITIAL_TRACKS[0];
      store.playTracks([track], 0);
      store.seek(50_000, 2_000);
      expect(store.positionMs).toBe(50_000);

      // До истечения таймаута далёкий тик игнорируется
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 10_000,
        durationMs: track.durationMs,
      }, 2_400);
      expect(store.positionMs).toBe(50_000);

      // После истечения таймаута (2_000 + 650 = 2_650) позиция снова синхронизируется с бэкендом
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 55_000,
        durationMs: track.durationMs,
      }, 2_700);
      expect(store.positionMs).toBe(55_000);
    } finally {
      store.destroy();
    }
  });

  it("does not trigger seek when clicking thumb without changing position", () => {
    const store = new PlayerStore();
    try {
      const track = INITIAL_TRACKS[0];
      store.playTracks([track], 0);
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 25_000,
        durationMs: track.durationMs,
      }, 1_000);

      store.beginScrub();
      store.commitScrub(25_000, 1_050);
      expect(store.isScrubbing).toBe(false);

      // Поскольку seek не отправлялся, обычный следующий тик принимается сразу без задержки
      store.applyPlaybackProgress({
        trackId: track.id,
        positionMs: 25_120,
        durationMs: track.durationMs,
      }, 1_100);
      expect(store.positionMs).toBe(25_120);
    } finally {
      store.destroy();
    }
  });

  it("ignores stale playback-progress ticks from the previous track after queue switches", () => {
    const lyricsSpy = vi
      .spyOn(api, "getTrackLyrics")
      .mockResolvedValue(null);
    const audioInfoSpy = vi
      .spyOn(api, "getTrackAudioInfo")
      .mockResolvedValue(null);
    const store = new PlayerStore();
    try {
      const [first, second, third] = INITIAL_TRACKS;
      store.applyQueueSnapshot({
        trackIds: [first.id, second.id, third.id],
        currentIndex: 0,
        shuffle: false,
        repeat: "off",
        revision: 1,
      });
      store.applyPlaybackProgress(
        {
          trackId: first.id,
          positionMs: 12_000,
          durationMs: first.durationMs,
        },
        1_000
      );
      expect(store.activeTrackId).toBe(first.id);
      expect(store.positionMs).toBe(12_000);

      // Бэкенд переключил очередь на второй трек (queue-changed пришёл до завершения Decoder::open)
      store.applyQueueSnapshot({
        trackIds: [first.id, second.id, third.id],
        currentIndex: 1,
        shuffle: false,
        repeat: "off",
        revision: 2,
      });
      expect(store.activeTrackId).toBe(second.id);
      expect(store.positionMs).toBe(0);
      expect(lyricsSpy).toHaveBeenLastCalledWith(second.id);

      // Запоздавший тик прогресса от первого трека НЕ должен откатывать activeTrackId и позицию назад
      store.applyPlaybackProgress(
        {
          trackId: first.id,
          positionMs: 12_100,
          durationMs: first.durationMs,
        },
        1_100
      );
      expect(store.activeTrackId).toBe(second.id);
      expect(store.positionMs).toBe(0);

      // Прогресс от актуального второго трека принимается нормально
      store.applyPlaybackProgress(
        {
          trackId: second.id,
          positionMs: 350,
          durationMs: second.durationMs,
        },
        1_200
      );
      expect(store.activeTrackId).toBe(second.id);
      expect(store.positionMs).toBe(350);
    } finally {
      lyricsSpy.mockRestore();
      audioInfoSpy.mockRestore();
      store.destroy();
    }
  });
});

describe("PlayerStore fullscreen lyrics auto-visibility & manual toggle", () => {
  it("hides lyrics column by default when track has no lyrics, allows manual toggle to inspect placeholder, and resets to auto on track change", async () => {
    const [trackWithLyrics, trackWithoutLyrics, trackFailedLyrics] = INITIAL_TRACKS;
    const lyricsSpy = vi
      .spyOn(api, "getTrackLyrics")
      .mockImplementation(async (trackId) => {
        if (trackId === trackWithLyrics.id) {
          return {
            trackId,
            source: "lrc",
            isSynced: true,
            lines: [{ timeMs: 0, text: "Hello world" }],
          };
        }
        if (trackId === trackFailedLyrics.id) {
          throw new Error("disk read error");
        }
        return null;
      });
    const audioInfoSpy = vi
      .spyOn(api, "getTrackAudioInfo")
      .mockResolvedValue(null);

    const store = new PlayerStore();
    try {
      // 1. Трек без текста — колонка по умолчанию скрыта (обложка по центру).
      store.playTracks(
        [trackWithoutLyrics, trackWithLyrics, trackFailedLyrics],
        0
      );
      await Promise.resolve();
      await Promise.resolve();
      expect(store.hasCurrentLyrics).toBe(false);
      expect(store.lyricsVisible).toBe(false);

      // 2. Пользователь вручную нажимает «Тт» — открывается колонка с заглушкой.
      store.toggleLyricsVisibility();
      expect(store.lyricsVisible).toBe(true);

      // Повторное нажатие снова скрывает заглушку.
      store.toggleLyricsVisibility();
      expect(store.lyricsVisible).toBe(false);

      // Снова открываем заглушку вручную и переключаем на трек с текстом.
      store.toggleLyricsVisibility();
      expect(store.lyricsVisible).toBe(true);

      // 3. Переключение на трек с текстом — авто-режим показывает текст.
      store.next();
      await Promise.resolve();
      await Promise.resolve();
      expect(store.hasCurrentLyrics).toBe(true);
      expect(store.lyricsVisible).toBe(true);

      // Пользователь вручную скрывает текст на текущем треке.
      store.toggleLyricsVisibility();
      expect(store.lyricsVisible).toBe(false);

      // 4. Переключение на трек с ошибкой чтения текста — остаётся скрыто (авто-режим).
      store.next();
      await Promise.resolve();
      await Promise.resolve();
      expect(store.hasCurrentLyrics).toBe(false);
      expect(store.lyricsVisible).toBe(false);

      // Открываем заглушку вручную на треке с ошибкой, затем возвращаемся к треку без текста:
      // ручной оверрайд сбрасывается и пустая колонка снова скрывается автоматически.
      store.toggleLyricsVisibility();
      expect(store.lyricsVisible).toBe(true);

      store.playQueueIndex(0);
      await Promise.resolve();
      await Promise.resolve();
      expect(store.hasCurrentLyrics).toBe(false);
      expect(store.lyricsVisible).toBe(false);
    } finally {
      lyricsSpy.mockRestore();
      audioInfoSpy.mockRestore();
      store.destroy();
    }
  });
});

describe("Bottom bar geometry parity between MiniPlayer and FullscreenPlayer", () => {
  it("uses identical height, grid template, padding, Play FAB scale, and right-zone controls without fly-in jump", () => {
    const SHARED_GRID =
      "grid-cols-[minmax(220px,1fr)_minmax(340px,1.8fr)_minmax(280px,1fr)]";

    const miniFooterMatch = /<footer\b[\s\S]*?>/.exec(miniPlayerSource);
    expect(miniFooterMatch).not.toBeNull();
    const miniFooterTag = miniFooterMatch?.[0] ?? "";
    expect(miniFooterTag).toContain("h-[112px]");
    expect(miniFooterTag).toContain(SHARED_GRID);
    expect(miniFooterTag).toContain("gap-5");
    expect(miniFooterTag).toContain("px-8");

    const fullscreenBarMatch =
      /<div\b[^>]*class="[^"]*\bfullscreen-bar\b[^"]*"[^>]*>/.exec(
        fullscreenPlayerSource
      );
    expect(fullscreenBarMatch).not.toBeNull();
    const fullscreenBarTag = fullscreenBarMatch?.[0] ?? "";
    expect(fullscreenBarTag).toContain("h-[112px]");
    expect(fullscreenBarTag).toContain(SHARED_GRID);
    expect(fullscreenBarTag).toContain("gap-5");
    expect(fullscreenBarTag).toContain("px-8");
    // Нижний бар не должен «вылетать» снизу при открытии полноэкранного плеера.
    expect(fullscreenBarTag).not.toContain("in:fly");

    // Оба бара используют одинаковую широкую кнопку Play/Pause (h-12 px-8, иконка 28).
    expect(miniPlayerSource).toContain("flex h-12 items-center justify-center rounded-[var(--md-sys-shape-fab)] px-8");
    expect(fullscreenPlayerSource).toContain("flex h-12 items-center justify-center rounded-[var(--md-sys-shape-fab)] px-8");

    // Одинаковый порядок 5 контролов в правой зоне: queue -> volume -> slider -> tune -> fullscreen.
    const extractRightZone = (src: string) => {
      const idx = src.indexOf("<!-- Right Zone: Queue + Volume + Audio Panel / EQ + Borderless Fullscreen button -->");
      expect(idx).toBeGreaterThan(-1);
      return src.slice(idx, idx + 4000);
    };
    const rightZones = [
      extractRightZone(miniPlayerSource),
      extractRightZone(fullscreenPlayerSource),
    ];
    for (const zone of rightZones) {
      const queueIdx = zone.indexOf('name="queue_music"');
      const volumeIdx = zone.indexOf('"volume_off"');
      const sliderIdx = zone.indexOf('m3-slider w-24');
      const tuneIdx = zone.indexOf('name="tune"');
      const fullscreenIdx = zone.indexOf('name="fullscreen"');
      expect(queueIdx).toBeGreaterThan(-1);
      expect(volumeIdx).toBeGreaterThan(queueIdx);
      expect(sliderIdx).toBeGreaterThan(volumeIdx);
      expect(tuneIdx).toBeGreaterThan(sliderIdx);
      expect(fullscreenIdx).toBeGreaterThan(tuneIdx);
    }
  });
});

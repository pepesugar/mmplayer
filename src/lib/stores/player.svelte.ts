import {
  clearQueue as ipcClearQueue,
  enqueue as ipcEnqueue,
  getQueue as ipcGetQueue,
  isTauriRuntime,
  moveQueueItem as ipcMoveQueueItem,
  nextTrack as ipcNextTrack,
  onPlaybackProgress,
  onPlayerState,
  onQueueChanged,
  onTrackEnded,
  onTrackError,
  onTrackStarted,
  pause as ipcPause,
  playLibraryShuffled as ipcPlayLibraryShuffled,
  playQueueIndex as ipcPlayQueueIndex,
  playTracks as ipcPlayTracks,
  playTracksShuffled as ipcPlayTracksShuffled,
  playerState as ipcPlayerState,
  previousTrack as ipcPreviousTrack,
  removeFromQueue as ipcRemoveFromQueue,
  resume as ipcResume,
  seek as ipcSeek,
  setRepeat as ipcSetRepeat,
  setShuffle as ipcSetShuffle,
  setVolume as ipcSetVolume,
  stop as ipcStop,
} from "$lib/api";
import { api } from "$lib/api/client";
import type {
  PlaybackState,
  QueueSnapshot,
  RepeatMode,
  Track,
  TrackAudioInfo,
  TrackLyrics,
} from "$lib/types";
import { clamp } from "$lib/utils/format";
import {
  getAdjacentTrackIds,
  type TrackStepHint,
} from "$lib/utils/trackTransition";
import { heroStore } from "./hero.svelte";
import { libraryStore } from "./library.svelte";
import { themeStore } from "./theme.svelte";

function shuffleArray<T>(items: T[]): T[] {
  const arr = [...items];
  for (let i = arr.length - 1; i > 0; i -= 1) {
    const j = Math.floor(Math.random() * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}

const SEEK_SETTLE_MIN_MS = 150;
const SEEK_GUARD_TIMEOUT_MS = 650;
const SEEK_MATCH_TOLERANCE_MS = 2000;

export class PlayerStore {
  queueIds = $state<number[]>([]);
  queueIndex = $state<number>(-1);
  activeTrackId = $state<number | null>(null);
  playbackState = $state<PlaybackState>("stopped");
  positionMs = $state<number>(0);
  backendDurationMs = $state<number>(0);
  volume = $state<number>(0.8);
  isMuted = $state<boolean>(false);
  repeatMode = $state<RepeatMode>("off");
  shuffle = $state<boolean>(false);
  lastError = $state<string | null>(null);
  isScrubbing = $state<boolean>(false);

  fullscreenOpen = $state<boolean>(false);
  /** Настоящий безрамочный полноэкранный режим окна ОС (скрывает шапку Windows). */
  osFullscreen = $state<boolean>(false);
  audioPanelOpen = $state<boolean>(false);
  queueOpen = $state<boolean>(false);
  currentLyrics = $state<TrackLyrics | null>(null);
  currentAudioInfo = $state<TrackAudioInfo | null>(null);
  private lyricsTrackId = $state<number | null>(null);
  private lyricsManualOverride = $state<boolean | null>(null);
  private pendingLyricsVisibleFallback = $state<boolean>(false);

  private timerId: ReturnType<typeof setInterval> | null = null;
  private unlisteners: Array<() => void> = [];
  private queueRevision = -1;
  private scrubDirty = false;
  private pendingSeekTargetMs: number | null = null;
  private pendingSeekNotBefore = 0;
  private pendingSeekUntil = 0;
  private _lastStepHint: TrackStepHint | null = null;
  private lastActivatedTrackId: number | null = null;

  get lastStepHint(): TrackStepHint | null {
    return this._lastStepHint;
  }

  consumeStepHint(): TrackStepHint | null {
    const hint = this._lastStepHint;
    this._lastStepHint = null;
    return hint;
  }

  isPlaying = $derived(this.playbackState === "playing");

  currentTrackId = $derived<number | null>(
    this.activeTrackId !== null
      ? this.activeTrackId
      : this.queueIndex >= 0 && this.queueIndex < this.queueIds.length
        ? this.queueIds[this.queueIndex]
        : null
  );

  currentTrack = $derived<Track | null>(
    this.currentTrackId !== null
      ? (libraryStore.getTrackById(this.currentTrackId) ?? null)
      : null
  );

  effectiveVolume = $derived(this.isMuted ? 0 : this.volume);

  hasCurrentLyrics = $derived<boolean>(
    Boolean(this.currentLyrics && this.currentLyrics.lines.length > 0)
  );

  /**
   * Видимость правой колонки с текстом в полноэкранном плеере:
   * - ручное нажатие «Тт» фиксирует состояние только для текущего трека;
   * - по умолчанию колонка открыта, если у трека есть текст, и скрыта (обложка по центру),
   *   если текста нет или его не удалось загрузить;
   * - пока текст нового трека загружается, удерживается предыдущее состояние без мигания.
   */
  lyricsVisible = $derived<boolean>(
    this.lyricsManualOverride !== null
      ? this.lyricsManualOverride
      : this.currentTrackId !== null && this.lyricsTrackId === this.currentTrackId
        ? this.hasCurrentLyrics
        : this.pendingLyricsVisibleFallback
  );

  async init(): Promise<void> {
    if (!isTauriRuntime()) return;

    try {
      const [snapshot, queueSnapshot] = await Promise.all([
        ipcPlayerState(),
        ipcGetQueue(),
      ]);
      this.playbackState = snapshot.state;
      this.activeTrackId = snapshot.trackId;
      this.positionMs = snapshot.positionMs;
      this.backendDurationMs = snapshot.durationMs;
      this.volume = clamp(snapshot.volume, 0, 1);
      this.shuffle = snapshot.shuffle;
      this.repeatMode = snapshot.repeat;
      this.applyQueueSnapshot(queueSnapshot);
      if (snapshot.trackId !== null) {
        this.onTrackActivated(snapshot.trackId);
      }

      const unsubs = await Promise.all([
        onPlaybackProgress((p) => {
          this.applyPlaybackProgress(p);
        }),
        onTrackStarted((p) => {
          this.clearSeekGuard();
          this.cancelScrub();
          this.activeTrackId = p.trackId;
          this.positionMs = p.positionMs ?? 0;
          if (p.durationMs !== undefined && p.durationMs > 0) {
            this.backendDurationMs = p.durationMs;
          }
          this.lastError = null;
          this.onTrackActivated(p.trackId);
        }),
        onTrackEnded(() => {
          // Backend handles queue advancement and play_events persistence
        }),
        onPlayerState((p) => {
          this.playbackState = p.state;
        }),
        onQueueChanged((q) => {
          this.applyQueueSnapshot(q);
        }),
        onTrackError((p) => {
          const track = libraryStore.getTrackById(p.trackId);
          const label = track ? `«${track.title}»` : `#${p.trackId}`;
          this.lastError = `Ошибка воспроизведения ${label}: ${p.message}`;
        }),
      ]);
      this.unlisteners = unsubs;
    } catch (err) {
      this.lastError = err instanceof Error ? err.message : String(err);
    }
  }

  clearError(): void {
    this.lastError = null;
  }

  playTracks(
    tracks: Track[],
    startIndex = 0,
    options?: { shuffle?: boolean }
  ): void {
    if (tracks.length === 0) return;

    this._lastStepHint = null;
    const ids = tracks.map((t) => t.id);
    const nextIndex = clamp(startIndex, 0, ids.length - 1);
    this.clearSeekGuard();
    this.cancelScrub();

    if (isTauriRuntime()) {
      this.lastError = null;
      this.queueIds = ids;
      this.queueIndex = nextIndex;
      this.positionMs = 0;
      const wantShuffle = options?.shuffle;

      void (async () => {
        try {
          if (wantShuffle === true) {
            this.shuffle = true;
            await ipcPlayTracksShuffled(ids);
            return;
          }
          if (wantShuffle !== undefined && wantShuffle !== this.shuffle) {
            this.shuffle = wantShuffle;
            await ipcSetShuffle(wantShuffle);
          }
          await ipcPlayTracks(ids, nextIndex);
        } catch (err) {
          this.lastError = err instanceof Error ? err.message : String(err);
          // Оптимистичную очередь нужно синхронизировать с бэкендом.
          void this.resyncQueue();
        }
      })();
      return;
    }

    // Browser / mock fallback
    let mockIds = ids;
    let mockIndex = nextIndex;
    if (options?.shuffle) {
      this.shuffle = true;
      mockIds = shuffleArray(ids);
      mockIndex = 0;
    } else if (options?.shuffle === false) {
      this.shuffle = false;
    }

    this.queueIds = mockIds;
    this.queueIndex = mockIndex;
    this.activeTrackId = mockIds[mockIndex];
    this.positionMs = 0;
    this.playbackState = "playing";
    this.onTrackActivated(this.activeTrackId);
    this.startTicker();
  }

  playLibraryShuffled(): void {
    this.clearSeekGuard();
    this.cancelScrub();
    this._lastStepHint = null;
    if (isTauriRuntime()) {
      this.lastError = null;
      this.shuffle = true;
      this.positionMs = 0;
      void ipcPlayLibraryShuffled().catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }
    this.playTracks(libraryStore.tracks, 0, { shuffle: true });
  }

  enqueueTrack(track: Track): void {
    if (isTauriRuntime()) {
      this.lastError = null;
      this.queueIds = [...this.queueIds, track.id];
      void ipcEnqueue([track.id]).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }

    this.queueIds = [...this.queueIds, track.id];
    if (this.activeTrackId === null) {
      this.queueIndex = 0;
      this.activeTrackId = track.id;
      this.positionMs = 0;
      this.playbackState = "playing";
      this.onTrackActivated(track.id);
      this.startTicker();
    }
  }

  togglePlayPause(): void {
    if (!this.currentTrack && this.activeTrackId === null) {
      if (libraryStore.tracks.length > 0) {
        this.playTracks(libraryStore.tracks, 0);
      }
      return;
    }

    if (isTauriRuntime()) {
      // Optimistic flip so the icon reacts instantly; player-state events
      // arrive up to 100 ms later. Roll back if the IPC call fails.
      const wasPlaying = this.playbackState === "playing";
      this.playbackState = wasPlaying ? "paused" : "playing";
      const call = wasPlaying ? ipcPause() : ipcResume();
      void call.catch((err) => {
        this.playbackState = wasPlaying ? "playing" : "paused";
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }

    if (
      this.playbackState === "stopped" &&
      this.currentTrack &&
      this.positionMs >= this.currentTrack.durationMs
    ) {
      this.positionMs = 0;
    }

    this.playbackState =
      this.playbackState === "playing" ? "paused" : "playing";
    if (this.isPlaying) {
      this.startTicker();
    } else {
      this.stopTicker();
    }
  }

  stop(): void {
    this.clearSeekGuard();
    this.cancelScrub();
    this.lastActivatedTrackId = null;
    if (isTauriRuntime()) {
      void ipcStop().catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }
    this.playbackState = "stopped";
    this.positionMs = 0;
    this.stopTicker();
  }

  next(): void {
    this.clearSeekGuard();
    this.cancelScrub();
    this._lastStepHint = { direction: 1, at: Date.now() };
    if (isTauriRuntime()) {
      void ipcNextTrack().catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }

    if (this.queueIds.length === 0) return;
    if (this.repeatMode === "one") {
      this.positionMs = 0;
      this.playbackState = "playing";
      this.startTicker();
      return;
    }

    const nextIdx = this.queueIndex + 1;
    if (nextIdx < this.queueIds.length) {
      this.queueIndex = nextIdx;
      this.activeTrackId = this.queueIds[nextIdx];
      this.positionMs = 0;
      this.playbackState = "playing";
      this.onTrackActivated(this.activeTrackId);
      this.startTicker();
    } else if (this.repeatMode === "all") {
      this.queueIndex = 0;
      this.activeTrackId = this.queueIds[0];
      this.positionMs = 0;
      this.playbackState = "playing";
      this.onTrackActivated(this.activeTrackId);
      this.startTicker();
    } else {
      this.playbackState = "stopped";
      this.positionMs = this.currentTrack?.durationMs ?? 0;
      this.stopTicker();
    }
  }

  previous(): void {
    this.clearSeekGuard();
    this.cancelScrub();
    if (isTauriRuntime()) {
      this._lastStepHint = { direction: -1, at: Date.now() };
      void ipcPreviousTrack().catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }

    if (this.queueIds.length === 0) return;
    if (this.positionMs > 3000) {
      this.positionMs = 0;
      return;
    }
    this._lastStepHint = { direction: -1, at: Date.now() };
    const prevIdx = this.queueIndex - 1;
    if (prevIdx >= 0) {
      this.queueIndex = prevIdx;
      this.activeTrackId = this.queueIds[prevIdx];
      this.positionMs = 0;
      this.playbackState = "playing";
      this.onTrackActivated(this.activeTrackId);
      this.startTicker();
    } else if (this.repeatMode === "all") {
      this.queueIndex = this.queueIds.length - 1;
      this.activeTrackId = this.queueIds[this.queueIndex];
      this.positionMs = 0;
      this.playbackState = "playing";
      this.onTrackActivated(this.activeTrackId);
      this.startTicker();
    } else {
      this.positionMs = 0;
    }
  }

  private getEffectiveDurationMs(): number {
    // durationMs === 0 means "unknown": fall back to the backend-reported duration.
    const trackDuration = this.currentTrack?.durationMs ?? 0;
    return trackDuration > 0 ? trackDuration : (this.backendDurationMs ?? 0);
  }

  private clearSeekGuard(): void {
    this.pendingSeekTargetMs = null;
    this.pendingSeekNotBefore = 0;
    this.pendingSeekUntil = 0;
  }

  applyPlaybackProgress(
    p: { trackId: number | null; positionMs: number; durationMs: number },
    now = Date.now()
  ): void {
    const expectedQueueTrackId =
      this.queueIndex >= 0 && this.queueIndex < this.queueIds.length
        ? this.queueIds[this.queueIndex]
        : null;

    // Игнорируем запоздавший тик прогресса от предыдущего трека, когда очередь и
    // activeTrackId уже переключились на новый трек (иначе обложка и название
    // дёрнутся назад и спровоцируют ложный обратный слайд).
    if (
      p.trackId !== null &&
      p.trackId !== this.activeTrackId &&
      expectedQueueTrackId !== null &&
      this.activeTrackId === expectedQueueTrackId
    ) {
      return;
    }

    if (p.trackId !== null && p.trackId !== this.activeTrackId) {
      this.activeTrackId = p.trackId;
      this.clearSeekGuard();
      this.cancelScrub();
      this.onTrackActivated(p.trackId);
    }
    if (p.durationMs > 0) {
      this.backendDurationMs = p.durationMs;
    }
    // Пока пользователь тянет ползунок, входящие тики не должны перебивать позицию.
    if (this.isScrubbing) {
      return;
    }
    if (this.pendingSeekTargetMs !== null) {
      if (now >= this.pendingSeekUntil) {
        this.clearSeekGuard();
      } else if (
        now >= this.pendingSeekNotBefore &&
        Math.abs(p.positionMs - this.pendingSeekTargetMs) <=
          SEEK_MATCH_TOLERANCE_MS
      ) {
        this.clearSeekGuard();
      } else {
        // Игнорируем устаревший тик позиции, выпущенный бэкендом до завершения seek.
        return;
      }
    }
    this.positionMs = p.positionMs;
  }

  beginScrub(): void {
    this.isScrubbing = true;
    this.scrubDirty = false;
  }

  previewScrub(ms: number): void {
    const duration = this.getEffectiveDurationMs();
    this.positionMs = clamp(ms, 0, duration);
    this.scrubDirty = true;
  }

  commitScrub(ms?: number, now = Date.now()): void {
    if (!this.isScrubbing) return;
    const wasDirty = this.scrubDirty;
    this.isScrubbing = false;
    this.scrubDirty = false;
    if (!wasDirty && ms === undefined) return;
    const target = ms !== undefined ? ms : this.positionMs;
    if (!wasDirty && target === this.positionMs) return;
    this.seek(target, now);
  }

  cancelScrub(): void {
    this.isScrubbing = false;
    this.scrubDirty = false;
  }

  seek(ms: number, now = Date.now()): void {
    const duration = this.getEffectiveDurationMs();
    const clamped = clamp(ms, 0, duration);
    this.positionMs = clamped;
    this.pendingSeekTargetMs = clamped;
    this.pendingSeekNotBefore = now + SEEK_SETTLE_MIN_MS;
    this.pendingSeekUntil = now + SEEK_GUARD_TIMEOUT_MS;
    if (isTauriRuntime()) {
      void ipcSeek(clamped).catch((err) => {
        this.clearSeekGuard();
        this.lastError = err instanceof Error ? err.message : String(err);
      });
    }
  }

  setVolume(value: number): void {
    this.volume = clamp(value, 0, 1);
    if (this.volume > 0 && this.isMuted) {
      this.isMuted = false;
    }
    if (isTauriRuntime()) {
      void ipcSetVolume(this.effectiveVolume).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
    }
  }

  toggleMute(): void {
    this.isMuted = !this.isMuted;
    if (isTauriRuntime()) {
      void ipcSetVolume(this.effectiveVolume).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
    }
  }

  cycleRepeatMode(): void {
    if (this.repeatMode === "off") this.repeatMode = "all";
    else if (this.repeatMode === "all") this.repeatMode = "one";
    else this.repeatMode = "off";

    if (isTauriRuntime()) {
      void ipcSetRepeat(this.repeatMode).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
    }
  }

  toggleShuffle(): void {
    this.shuffle = !this.shuffle;
    if (isTauriRuntime()) {
      void ipcSetShuffle(this.shuffle).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
    }

    if (
      this.shuffle &&
      this.queueIds.length > 2 &&
      this.currentTrackId !== null
    ) {
      const current = this.currentTrackId;
      const rest = shuffleArray(this.queueIds.filter((id) => id !== current));
      this.queueIds = [current, ...rest];
      this.queueIndex = 0;
    }
  }

  openFullscreen(): void {
    if (!this.currentTrack) return;
    this.fullscreenOpen = true;
  }

  async enterOsFullscreen(): Promise<void> {
    if (!this.fullscreenOpen) {
      if (!this.currentTrack) return;
      this.fullscreenOpen = true;
    }
    if (this.osFullscreen) return;
    this.osFullscreen = true;
    const actual = await api.setWindowFullscreen(true);
    this.osFullscreen = actual;
  }

  async exitOsFullscreen(): Promise<void> {
    if (!this.osFullscreen) return;
    this.osFullscreen = false;
    await api.setWindowFullscreen(false);
  }

  async toggleOsFullscreen(): Promise<void> {
    if (this.osFullscreen) {
      await this.exitOsFullscreen();
    } else {
      await this.enterOsFullscreen();
    }
  }

  closeFullscreen(): void {
    const wasOsFullscreen = this.osFullscreen;
    if (wasOsFullscreen) {
      this.osFullscreen = false;
      void api.setWindowFullscreen(false);
    }
    if (this.fullscreenOpen && this.currentTrack && !wasOsFullscreen) {
      heroStore.startReturnFlight("player:fullscreen", {
        coverUrl: this.currentTrack.albumCoverUrl,
        placeholderIcon: "album",
        circular: false,
        alt: this.currentTrack.albumTitle,
      });
    }
    this.fullscreenOpen = false;
    this.audioPanelOpen = false;
  }

  applyQueueSnapshot(snapshot: QueueSnapshot): void {
    if (snapshot.revision < this.queueRevision) return;
    const prevActiveId = this.activeTrackId;
    this.queueRevision = snapshot.revision;
    this.queueIds = [...snapshot.trackIds];
    this.queueIndex = snapshot.currentIndex ?? -1;
    this.shuffle = snapshot.shuffle;
    this.repeatMode = snapshot.repeat;
    if (snapshot.currentIndex === null || snapshot.trackIds.length === 0) {
      // Очищаем активный трек всегда, когда очередь не указывает на трек,
      // кроме случая активного воспроизведения (события могут приходить
      // в произвольном порядке внутри одного тика эмиттера).
      if (this.playbackState !== "playing") {
        this.activeTrackId = null;
        this.lastActivatedTrackId = null;
      }
    } else if (
      snapshot.currentIndex >= 0 &&
      snapshot.currentIndex < snapshot.trackIds.length
    ) {
      this.activeTrackId = snapshot.trackIds[snapshot.currentIndex];
    }

    if (this.activeTrackId !== null && this.activeTrackId !== prevActiveId) {
      this.clearSeekGuard();
      this.cancelScrub();
      this.positionMs = 0;
      this.onTrackActivated(this.activeTrackId);
    }
  }

  playQueueIndex(index: number): void {
    if (index < 0 || index >= this.queueIds.length) return;
    this.lastError = null;
    this.clearSeekGuard();
    this.cancelScrub();

    if (isTauriRuntime()) {
      this.queueIndex = index;
      this.activeTrackId = this.queueIds[index];
      this.positionMs = 0;
      this.onTrackActivated(this.activeTrackId);
      void ipcPlayQueueIndex(index).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
        void this.resyncQueue();
      });
      return;
    }

    this.queueIndex = index;
    this.activeTrackId = this.queueIds[index];
    this.positionMs = 0;
    this.playbackState = "playing";
    this.onTrackActivated(this.activeTrackId);
    this.startTicker();
  }

  removeFromQueue(index: number): void {
    if (index < 0 || index >= this.queueIds.length) return;
    this.lastError = null;

    const wasCurrent = index === this.queueIndex;
    const nextIds = this.queueIds.filter((_, i) => i !== index);
    let nextIndex = this.queueIndex;
    if (nextIds.length === 0) {
      nextIndex = -1;
    } else if (index < this.queueIndex) {
      nextIndex = this.queueIndex - 1;
    } else if (wasCurrent) {
      nextIndex = index < nextIds.length ? index : -1;
    }

    this.queueIds = nextIds;
    this.queueIndex = nextIndex;

    if (isTauriRuntime()) {
      void ipcRemoveFromQueue(index).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
        void this.resyncQueue();
      });
      return;
    }

    if (wasCurrent) {
      if (nextIndex >= 0 && nextIndex < nextIds.length) {
        this.activeTrackId = nextIds[nextIndex];
        this.positionMs = 0;
        this.playbackState = "playing";
        this.onTrackActivated(this.activeTrackId);
        this.startTicker();
      } else {
        this.activeTrackId = null;
        this.positionMs = 0;
        this.playbackState = "stopped";
        this.stopTicker();
      }
    }
  }

  moveQueueItem(fromIndex: number, toIndex: number): void {
    const len = this.queueIds.length;
    if (
      fromIndex < 0 ||
      fromIndex >= len ||
      toIndex < 0 ||
      toIndex >= len ||
      fromIndex === toIndex
    ) {
      return;
    }
    this.lastError = null;

    const nextIds = [...this.queueIds];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);

    let nextIndex = this.queueIndex;
    if (this.queueIndex === fromIndex) {
      nextIndex = toIndex;
    } else if (fromIndex < this.queueIndex && toIndex >= this.queueIndex) {
      nextIndex = this.queueIndex - 1;
    } else if (fromIndex > this.queueIndex && toIndex <= this.queueIndex) {
      nextIndex = this.queueIndex + 1;
    }

    this.queueIds = nextIds;
    this.queueIndex = nextIndex;

    if (isTauriRuntime()) {
      void ipcMoveQueueItem(fromIndex, toIndex).catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
        void this.resyncQueue();
      });
    }
  }

  clearQueue(): void {
    this.lastError = null;
    this.clearSeekGuard();
    this.cancelScrub();
    this._lastStepHint = null;
    this.lastActivatedTrackId = null;
    this.currentLyrics = null;
    this.lyricsTrackId = null;
    this.lyricsManualOverride = null;
    this.pendingLyricsVisibleFallback = false;
    this.queueIds = [];
    this.queueIndex = -1;
    this.activeTrackId = null;
    this.positionMs = 0;
    this.playbackState = "stopped";
    this.stopTicker();

    if (isTauriRuntime()) {
      void ipcClearQueue().catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
        void this.resyncQueue();
      });
    }
  }

  openQueue(): void {
    this.queueOpen = true;
  }

  closeQueue(): void {
    this.queueOpen = false;
  }

  toggleQueue(): void {
    this.queueOpen = !this.queueOpen;
  }

  private async resyncQueue(): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      const snapshot = await ipcGetQueue();
      this.queueRevision = -1;
      this.applyQueueSnapshot(snapshot);
    } catch {
      // keep existing lastError
    }
  }

  toggleAudioPanel(): void {
    this.audioPanelOpen = !this.audioPanelOpen;
  }

  closeAudioPanel(): void {
    this.audioPanelOpen = false;
  }

  toggleLyricsVisibility(): void {
    this.lyricsManualOverride = !this.lyricsVisible;
  }

  private onTrackActivated(trackId: number): void {
    const alreadyActivated = this.lastActivatedTrackId === trackId;
    this.lastActivatedTrackId = trackId;
    this.prefetchNextTrackCover();
    if (alreadyActivated) return;

    this.pendingLyricsVisibleFallback = this.lyricsVisible;
    this.lyricsManualOverride = null;

    const track = libraryStore.getTrackById(trackId);
    if (track) {
      void themeStore.setSeedFromCover(
        track.albumCoverUrl,
        track.albumAccentColor
      );
    }
    if (this.currentAudioInfo?.trackId !== trackId) {
      this.currentAudioInfo = null;
    }
    void this.loadLyrics(trackId);
    void this.loadAudioInfo(trackId);
  }

  private prefetchNextTrackCover(): void {
    const { nextId } = getAdjacentTrackIds(
      this.queueIds,
      this.queueIndex,
      this.repeatMode
    );
    if (nextId === null || nextId === this.currentTrackId) return;
    const nextTrack = libraryStore.getTrackById(nextId);
    if (nextTrack?.albumCoverUrl) {
      themeStore.prefetchCover(nextTrack.albumCoverUrl);
    }
  }

  private async loadLyrics(trackId: number): Promise<void> {
    let lyrics: TrackLyrics | null = null;
    try {
      lyrics = await api.getTrackLyrics(trackId);
    } catch {
      lyrics = null;
    }
    if (this.currentTrackId === trackId) {
      this.currentLyrics = lyrics;
      this.lyricsTrackId = trackId;
    }
  }

  private async loadAudioInfo(trackId: number): Promise<void> {
    const info = await api.getTrackAudioInfo(trackId);
    if (this.currentTrackId === trackId) {
      this.currentAudioInfo = info;
    }
  }

  private startTicker(): void {
    this.stopTicker();
    this.timerId = setInterval(() => {
      if (!this.isPlaying || !this.currentTrack || this.isScrubbing) return;
      const nextPos = this.positionMs + 250;
      if (nextPos >= this.currentTrack.durationMs) {
        this.next();
      } else {
        this.positionMs = nextPos;
      }
    }, 250);
  }

  private stopTicker(): void {
    if (this.timerId !== null) {
      clearInterval(this.timerId);
      this.timerId = null;
    }
  }

  destroy(): void {
    this.stopTicker();
    for (const unlisten of this.unlisteners) {
      unlisten();
    }
    this.unlisteners = [];
  }
}

export const playerStore = new PlayerStore();

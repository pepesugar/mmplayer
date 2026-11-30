import {
  enqueue as ipcEnqueue,
  isTauriRuntime,
  nextTrack as ipcNextTrack,
  onPlaybackProgress,
  onPlayerState,
  onTrackEnded,
  onTrackError,
  onTrackStarted,
  pause as ipcPause,
  playLibraryShuffled as ipcPlayLibraryShuffled,
  playTracks as ipcPlayTracks,
  playTracksShuffled as ipcPlayTracksShuffled,
  playerState as ipcPlayerState,
  previousTrack as ipcPreviousTrack,
  resume as ipcResume,
  seek as ipcSeek,
  setRepeat as ipcSetRepeat,
  setShuffle as ipcSetShuffle,
  setVolume as ipcSetVolume,
  stop as ipcStop,
} from "$lib/api";
import { api } from "$lib/api/client";
import type { PlaybackState, RepeatMode, Track, TrackLyrics } from "$lib/types";
import { clamp } from "$lib/utils/format";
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

  fullscreenOpen = $state<boolean>(false);
  audioPanelOpen = $state<boolean>(false);
  lyricsVisible = $state<boolean>(true);
  currentLyrics = $state<TrackLyrics | null>(null);

  private timerId: ReturnType<typeof setInterval> | null = null;
  private unlisteners: Array<() => void> = [];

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

  async init(): Promise<void> {
    if (!isTauriRuntime()) return;

    try {
      const snapshot = await ipcPlayerState();
      this.playbackState = snapshot.state;
      this.activeTrackId = snapshot.trackId;
      this.positionMs = snapshot.positionMs;
      this.backendDurationMs = snapshot.durationMs;
      this.volume = clamp(snapshot.volume, 0, 1);
      this.shuffle = snapshot.shuffle;
      this.repeatMode = snapshot.repeat;
      if (snapshot.trackId !== null) {
        this.onTrackActivated(snapshot.trackId);
      }

      const unsubs = await Promise.all([
        onPlaybackProgress((p) => {
          if (p.trackId !== null && p.trackId !== this.activeTrackId) {
            this.activeTrackId = p.trackId;
            this.onTrackActivated(p.trackId);
          }
          this.positionMs = p.positionMs;
          if (p.durationMs > 0) {
            this.backendDurationMs = p.durationMs;
          }
        }),
        onTrackStarted((p) => {
          this.activeTrackId = p.trackId;
          this.positionMs = 0;
          this.lastError = null;
          this.onTrackActivated(p.trackId);
        }),
        onTrackEnded(() => {
          // Backend handles queue advancement and play_events persistence
        }),
        onPlayerState((p) => {
          this.playbackState = p.state;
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

    const ids = tracks.map((t) => t.id);
    const nextIndex = clamp(startIndex, 0, ids.length - 1);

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
      const nextCall =
        this.playbackState === "playing" ? ipcPause() : ipcResume();
      void nextCall.catch((err) => {
        this.lastError = err instanceof Error ? err.message : String(err);
      });
      return;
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
    if (isTauriRuntime()) {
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

  seek(ms: number): void {
    const duration =
      this.currentTrack?.durationMs ?? this.backendDurationMs ?? 0;
    const clamped = clamp(ms, 0, duration);
    this.positionMs = clamped;
    if (isTauriRuntime()) {
      void ipcSeek(clamped).catch((err) => {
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

  closeFullscreen(): void {
    if (this.fullscreenOpen && this.currentTrack) {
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

  toggleAudioPanel(): void {
    this.audioPanelOpen = !this.audioPanelOpen;
  }

  closeAudioPanel(): void {
    this.audioPanelOpen = false;
  }

  toggleLyricsVisibility(): void {
    this.lyricsVisible = !this.lyricsVisible;
  }

  private onTrackActivated(trackId: number): void {
    const track = libraryStore.getTrackById(trackId);
    if (track) {
      void themeStore.setSeedFromCover(
        track.albumCoverUrl,
        track.albumAccentColor
      );
    }
    void this.loadLyrics(trackId);
  }

  private async loadLyrics(trackId: number): Promise<void> {
    const lyrics = await api.getTrackLyrics(trackId);
    if (this.currentTrackId === trackId) {
      this.currentLyrics = lyrics;
    }
  }

  private startTicker(): void {
    this.stopTicker();
    this.timerId = setInterval(() => {
      if (!this.isPlaying || !this.currentTrack) return;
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

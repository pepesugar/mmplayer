import { api } from "$lib/api/client";
import type { RepeatMode, Track, TrackLyrics } from "$lib/types";
import { clamp } from "$lib/utils/format";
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
  isPlaying = $state<boolean>(false);
  positionMs = $state<number>(0);
  volume = $state<number>(0.8);
  isMuted = $state<boolean>(false);
  repeatMode = $state<RepeatMode>("off");
  shuffle = $state<boolean>(false);

  fullscreenOpen = $state<boolean>(false);
  audioPanelOpen = $state<boolean>(false);
  lyricsVisible = $state<boolean>(true);
  currentLyrics = $state<TrackLyrics | null>(null);

  private timerId: ReturnType<typeof setInterval> | null = null;

  currentTrackId = $derived<number | null>(
    this.queueIndex >= 0 && this.queueIndex < this.queueIds.length
      ? this.queueIds[this.queueIndex]
      : null
  );

  currentTrack = $derived<Track | null>(
    this.currentTrackId !== null
      ? (libraryStore.getTrackById(this.currentTrackId) ?? null)
      : null
  );

  effectiveVolume = $derived(this.isMuted ? 0 : this.volume);

  playTracks(
    tracks: Track[],
    startIndex = 0,
    options?: { shuffle?: boolean }
  ): void {
    if (tracks.length === 0) return;

    let ids = tracks.map((t) => t.id);
    let nextIndex = clamp(startIndex, 0, ids.length - 1);

    if (options?.shuffle) {
      this.shuffle = true;
      ids = shuffleArray(ids);
      nextIndex = 0;
    } else if (options?.shuffle === false) {
      this.shuffle = false;
    }

    this.queueIds = ids;
    this.queueIndex = nextIndex;
    this.positionMs = 0;
    this.isPlaying = true;
    this.onTrackActivated();
    this.startTicker();
  }

  playLibraryShuffled(): void {
    this.playTracks(libraryStore.tracks, 0, { shuffle: true });
  }

  togglePlayPause(): void {
    if (!this.currentTrack) {
      if (libraryStore.tracks.length > 0) {
        this.playTracks(libraryStore.tracks, 0);
      }
      return;
    }
    this.isPlaying = !this.isPlaying;
    if (this.isPlaying) {
      this.startTicker();
    } else {
      this.stopTicker();
    }
  }

  next(): void {
    if (this.queueIds.length === 0) return;
    if (this.repeatMode === "one") {
      this.positionMs = 0;
      this.isPlaying = true;
      this.startTicker();
      return;
    }

    const nextIdx = this.queueIndex + 1;
    if (nextIdx < this.queueIds.length) {
      this.queueIndex = nextIdx;
      this.positionMs = 0;
      this.isPlaying = true;
      this.onTrackActivated();
      this.startTicker();
    } else if (this.repeatMode === "all") {
      this.queueIndex = 0;
      this.positionMs = 0;
      this.isPlaying = true;
      this.onTrackActivated();
      this.startTicker();
    } else {
      this.isPlaying = false;
      this.positionMs = this.currentTrack?.durationMs ?? 0;
      this.stopTicker();
    }
  }

  previous(): void {
    if (this.queueIds.length === 0) return;
    if (this.positionMs > 3000) {
      this.positionMs = 0;
      return;
    }
    const prevIdx = this.queueIndex - 1;
    if (prevIdx >= 0) {
      this.queueIndex = prevIdx;
      this.positionMs = 0;
      this.isPlaying = true;
      this.onTrackActivated();
      this.startTicker();
    } else if (this.repeatMode === "all") {
      this.queueIndex = this.queueIds.length - 1;
      this.positionMs = 0;
      this.isPlaying = true;
      this.onTrackActivated();
      this.startTicker();
    } else {
      this.positionMs = 0;
    }
  }

  seek(ms: number): void {
    const duration = this.currentTrack?.durationMs ?? 0;
    this.positionMs = clamp(ms, 0, duration);
  }

  setVolume(value: number): void {
    this.volume = clamp(value, 0, 1);
    if (this.volume > 0 && this.isMuted) {
      this.isMuted = false;
    }
  }

  toggleMute(): void {
    this.isMuted = !this.isMuted;
  }

  cycleRepeatMode(): void {
    if (this.repeatMode === "off") this.repeatMode = "all";
    else if (this.repeatMode === "all") this.repeatMode = "one";
    else this.repeatMode = "off";
  }

  toggleShuffle(): void {
    this.shuffle = !this.shuffle;
    if (this.shuffle && this.queueIds.length > 2 && this.currentTrackId !== null) {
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

  private onTrackActivated(): void {
    const track = this.currentTrack;
    if (!track) return;
    themeStore.setSeedHex(track.albumAccentColor);
    void this.loadLyrics(track.id);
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
  }
}

export const playerStore = new PlayerStore();

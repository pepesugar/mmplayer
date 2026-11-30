import { api } from "$lib/api/client";
import { EQ_FREQUENCIES, type DspState } from "$lib/types";
import { clamp } from "$lib/utils/format";

const DEFAULT_BANDS = () => EQ_FREQUENCIES.map(() => 0);

export class DspStore {
  bypass = $state<boolean>(true);
  crossfadeSec = $state<number>(2.0);
  preampDb = $state<number>(0.0);
  bands = $state<number[]>(DEFAULT_BANDS());

  snapshot = $derived<DspState>({
    bypass: this.bypass,
    crossfadeSec: this.crossfadeSec,
    preampDb: this.preampDb,
    bands: [...this.bands],
  });

  setBypass(bypass: boolean): void {
    this.bypass = bypass;
    void api.syncDspState(this.snapshot);
  }

  toggleBypass(): void {
    this.setBypass(!this.bypass);
  }

  setCrossfade(sec: number): void {
    this.crossfadeSec = Math.round(clamp(sec, 0, 12) * 10) / 10;
    void api.syncDspState(this.snapshot);
  }

  setPreamp(db: number): void {
    this.preampDb = Math.round(clamp(db, -12, 12) * 10) / 10;
    if (this.preampDb !== 0 && this.bypass) {
      this.bypass = false;
    }
    void api.syncDspState(this.snapshot);
  }

  setBand(index: number, db: number): void {
    if (index < 0 || index >= this.bands.length) return;
    const clamped = Math.round(clamp(db, -12, 12) * 10) / 10;
    const next = [...this.bands];
    next[index] = clamped;
    this.bands = next;
    if (clamped !== 0 && this.bypass) {
      this.bypass = false;
    }
    void api.syncDspState(this.snapshot);
  }

  reset(): void {
    this.preampDb = 0.0;
    this.bands = DEFAULT_BANDS();
    void api.syncDspState(this.snapshot);
  }

  applyState(state: DspState): void {
    this.bypass = state.bypass;
    this.crossfadeSec = Math.round(clamp(state.crossfadeSec, 0, 12) * 10) / 10;
    this.preampDb = Math.round(clamp(state.preampDb, -12, 12) * 10) / 10;
    if (state.bands.length === EQ_FREQUENCIES.length) {
      this.bands = state.bands.map((b) => Math.round(clamp(b, -12, 12) * 10) / 10);
    }
    void api.syncDspState(this.snapshot);
  }
}

export const dspStore = new DspStore();

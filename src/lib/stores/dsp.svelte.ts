import { api } from "$lib/api/client";
import { EQ_FREQUENCIES, type DspState } from "$lib/types";
import { clamp } from "$lib/utils/format";

const DEFAULT_BANDS = () => EQ_FREQUENCIES.map(() => 0);

function roundTenth(value: number): number {
  return Math.round(value * 10) / 10;
}

/**
 * Formats an EQ band gain in dB for compact tabular readout:
 * integers without trailing ".0", halves with one decimal ("+3.5", "-0.5", "0").
 */
export function formatBandDb(db: number): string {
  const rounded = roundTenth(Number.isFinite(db) ? db : 0);
  if (Object.is(rounded, -0) || rounded === 0) return "0";
  const text = Number.isInteger(rounded) ? rounded.toFixed(0) : rounded.toFixed(1);
  return rounded > 0 ? `+${text}` : text;
}

export class DspStore {
  bypass = $state<boolean>(true);
  crossfadeSec = $state<number>(2.0);
  preampDb = $state<number>(0.0);
  bands = $state<number[]>(DEFAULT_BANDS());

  /** Цепочка сохранений: IPC-запросы уходят строго в порядке вызовов,
   * чтобы быстрое движение слайдера не перезаписало состояние старым. */
  private syncChain: Promise<void> = Promise.resolve();

  private sync(): void {
    const snapshot = this.snapshot;
    this.syncChain = this.syncChain
      .catch(() => undefined)
      .then(() => api.syncDspState(snapshot))
      .then(() => undefined);
  }

  snapshot = $derived<DspState>({
    bypass: this.bypass,
    crossfadeSec: this.crossfadeSec,
    preampDb: this.preampDb,
    bands: [...this.bands],
  });

  async init(): Promise<void> {
    const saved = await api.loadDspState();
    if (!saved) return;
    this.hydrate(saved);
  }

  hydrate(state: DspState): void {
    this.bypass = Boolean(state.bypass);
    this.crossfadeSec = roundTenth(
      clamp(Number.isFinite(state.crossfadeSec) ? state.crossfadeSec : 2.0, 0, 12)
    );
    this.preampDb = roundTenth(
      clamp(Number.isFinite(state.preampDb) ? state.preampDb : 0.0, -12, 12)
    );
    this.bands = EQ_FREQUENCIES.map((_, idx) => {
      const raw = state.bands?.[idx];
      const finite = typeof raw === "number" && Number.isFinite(raw) ? raw : 0;
      return roundTenth(clamp(finite, -12, 12));
    });
  }

  setBypass(bypass: boolean): void {
    this.bypass = bypass;
    this.sync();
  }

  toggleBypass(): void {
    this.setBypass(!this.bypass);
  }

  setCrossfade(sec: number): void {
    this.crossfadeSec = roundTenth(clamp(sec, 0, 12));
    this.sync();
  }

  setPreamp(db: number): void {
    this.preampDb = roundTenth(clamp(db, -12, 12));
    if (this.preampDb !== 0 && this.bypass) {
      this.bypass = false;
    }
    this.sync();
  }

  stepPreamp(delta: number): void {
    this.setPreamp(this.preampDb + delta);
  }

  setBand(index: number, db: number): void {
    if (index < 0 || index >= this.bands.length) return;
    const clamped = roundTenth(clamp(db, -12, 12));
    const next = [...this.bands];
    next[index] = clamped;
    this.bands = next;
    if (clamped !== 0 && this.bypass) {
      this.bypass = false;
    }
    this.sync();
  }

  resetBand(index: number): void {
    this.setBand(index, 0);
  }

  reset(): void {
    this.preampDb = 0.0;
    this.bands = DEFAULT_BANDS();
    this.sync();
  }
}

export const dspStore = new DspStore();

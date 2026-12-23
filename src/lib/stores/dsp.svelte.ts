import { api } from "$lib/api/client";
import {
  EQ_FREQUENCIES,
  type DspState,
  type EqMode,
  type ParamBand,
  type ParamBandType,
  type ReplayGainMode,
} from "$lib/types";
import { clamp } from "$lib/utils/format";

const DEFAULT_BANDS = () => EQ_FREQUENCIES.map(() => 0);

export const PARAM_BAND_LIMIT = 8;
const PARAM_MIN_FREQ_HZ = 20.0;
const PARAM_MAX_FREQ_HZ = 20000.0;
const PARAM_MIN_Q = 0.1;
const PARAM_MAX_Q = 8.0;
const EQ_MIN_GAIN_DB = -12;
const EQ_MAX_GAIN_DB = 12;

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
  eqMode = $state<EqMode>("graphic");
  parametricBands = $state<ParamBand[]>([]);
  replayGainMode = $state<ReplayGainMode>("off");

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
    eqMode: this.eqMode,
    parametricBands: this.parametricBands.map((band) => ({ ...band })),
    replayGainMode: this.replayGainMode,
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
    this.eqMode =
      state.eqMode === "parametric" || state.eqMode === "graphic"
        ? state.eqMode
        : "graphic";
    this.parametricBands = normalizeParamBands(state.parametricBands);
    this.replayGainMode =
      state.replayGainMode === "track" ||
      state.replayGainMode === "album" ||
      state.replayGainMode === "manual"
        ? state.replayGainMode
        : "off";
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

  setEqMode(mode: EqMode): void {
    if (mode !== "graphic" && mode !== "parametric") return;
    this.eqMode = mode;
    if (this.bypass) this.bypass = false;
    this.sync();
  }

  setReplayGainMode(mode: ReplayGainMode): void {
    if (mode !== "off" && mode !== "track" && mode !== "album" && mode !== "manual") return;
    this.replayGainMode = mode;
    // Авто-включение DSP — только для ReplayGain-режимов; Manual сам по себе
    // нейтрален (preamp применяет DspProcessor, setPreamp включит DSP при ≠0).
    if (mode !== "off" && mode !== "manual" && this.bypass) this.bypass = false;
    this.sync();
  }

  addParamBand(bandType: ParamBandType = "peaking"): void {
    if (this.parametricBands.length >= PARAM_BAND_LIMIT) return;
    this.parametricBands = [
      ...this.parametricBands,
      {
        bandType,
        freqHz: bandType === "lowCut" || bandType === "highCut" ? 80 : 1000,
        gainDb: 0,
        q: 1.0,
      },
    ];
    if (this.bypass) this.bypass = false;
    this.sync();
  }

  updateParamBand(index: number, patch: Partial<ParamBand>): void {
    if (index < 0 || index >= this.parametricBands.length) return;
    const next = [...this.parametricBands];
    next[index] = normalizeParamBand({ ...next[index], ...patch });
    this.parametricBands = next;
    if (this.bypass) this.bypass = false;
    this.sync();
  }

  removeParamBand(index: number): void {
    if (index < 0 || index >= this.parametricBands.length) return;
    this.parametricBands = this.parametricBands.filter((_, i) => i !== index);
    this.sync();
  }

  resetParametricBands(): void {
    this.parametricBands = [];
    this.sync();
  }
}

/** Клампит полосу к допустимым границам (зеркало Rust ParamBand::normalized). */
export function normalizeParamBand(band: ParamBand): ParamBand {
  const freqHz = Number.isFinite(band.freqHz)
    ? clamp(band.freqHz, PARAM_MIN_FREQ_HZ, PARAM_MAX_FREQ_HZ)
    : 1000;
  const q = Number.isFinite(band.q)
    ? clamp(band.q, PARAM_MIN_Q, PARAM_MAX_Q)
    : 1.0;
  const gainDb = Number.isFinite(band.gainDb)
    ? clamp(band.gainDb, EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
    : 0;
  return { ...band, freqHz, q, gainDb };
}

/** Нормализует массив полос: лимит 8, каждая полоса клампится. */
export function normalizeParamBands(
  bands: ParamBand[] | undefined
): ParamBand[] {
  if (!Array.isArray(bands)) return [];
  return bands.slice(0, PARAM_BAND_LIMIT).map(normalizeParamBand);
}

export const dspStore = new DspStore();

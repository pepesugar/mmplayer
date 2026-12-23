import type { ParamBand, ParamBandType } from "$lib/types";

/**
 * Расчёт АЧХ для визуального параметрического эквалайзера (канвас во вкладке
 * «Звук»). Формулы biquad-коэффициентов — зеркало Rust-реализации
 * (src-tauri/src/dsp/mod.rs, Audio EQ Cookbook, S = sqrt(2)), поэтому кривая
 * на канвасе совпадает с реальным звуком, который делает DspProcessor.
 */

const GAIN_EPSILON_DB = 1e-4;

/** Частота дискретизации для отображения кривой (визуальная оценка). */
export const EQ_RESPONSE_SAMPLE_RATE = 48000;

interface BiquadCoeffs {
  b0: number;
  b1: number;
  b2: number;
  a0: number;
  a1: number;
  a2: number;
}

/** Нейтральный фильтр: |H| = 1 (0 дБ) на любой частоте. */
const IDENTITY: BiquadCoeffs = {
  b0: 1,
  b1: 0,
  b2: 0,
  a0: 1,
  a1: 0,
  a2: 0,
};

/**
 * Коэффициенты одного фильтра. Возвращает identity, если полоса деградирует
 * (та же валидация, что в Rust: частота/вне Найквиста, q <= 0, нулевой гейн
 * для гейновых типов).
 */
function coeffsFor(band: ParamBand, sampleRate: number): BiquadCoeffs {
  const freq = band.freqHz;
  const q = band.q;
  if (
    sampleRate <= 0 ||
    freq <= 0 ||
    q <= 0 ||
    freq >= sampleRate * 0.49 ||
    !Number.isFinite(freq) ||
    !Number.isFinite(q)
  ) {
    return IDENTITY;
  }

  const bandType: ParamBandType = band.bandType;
  // Гейновые типы: при нулевом гейне фильтр нейтрален (как в Rust).
  if (
    (bandType === "peaking" ||
      bandType === "lowShelf" ||
      bandType === "highShelf") &&
    Math.abs(band.gainDb) < GAIN_EPSILON_DB
  ) {
    return IDENTITY;
  }

  const omega0 = (2 * Math.PI * freq) / sampleRate;
  const cosW0 = Math.cos(omega0);
  const sinW0 = Math.sin(omega0);

  switch (bandType) {
    case "peaking": {
      const a = Math.pow(10, band.gainDb / 40);
      const alpha = sinW0 / (2 * q);
      return {
        b0: 1 + alpha * a,
        b1: -2 * cosW0,
        b2: 1 - alpha * a,
        a0: 1 + alpha / a,
        a1: -2 * cosW0,
        a2: 1 - alpha / a,
      };
    }
    case "lowShelf": {
      const a = Math.pow(10, band.gainDb / 40);
      const alpha = (sinW0 / 2) * Math.SQRT2;
      return {
        b0: a * (a + 1 - (a - 1) * cosW0 + 2 * alpha),
        b1: 2 * a * (a - 1 - (a + 1) * cosW0),
        b2: a * (a + 1 - (a - 1) * cosW0 - 2 * alpha),
        a0: a + 1 + (a - 1) * cosW0 + 2 * alpha,
        a1: -2 * (a - 1 + (a + 1) * cosW0),
        a2: a + 1 + (a - 1) * cosW0 - 2 * alpha,
      };
    }
    case "highShelf": {
      const a = Math.pow(10, band.gainDb / 40);
      const alpha = (sinW0 / 2) * Math.SQRT2;
      return {
        b0: a * (a + 1 + (a - 1) * cosW0 + 2 * alpha),
        b1: -2 * a * (a - 1 + (a + 1) * cosW0),
        b2: a * (a + 1 + (a - 1) * cosW0 - 2 * alpha),
        a0: a + 1 - (a - 1) * cosW0 + 2 * alpha,
        a1: 2 * (a - 1 - (a + 1) * cosW0),
        a2: a + 1 - (a - 1) * cosW0 - 2 * alpha,
      };
    }
    case "lowCut": {
      const alpha = sinW0 / (2 * q);
      return {
        b0: (1 + cosW0) / 2,
        b1: -(1 + cosW0),
        b2: (1 + cosW0) / 2,
        a0: 1 + alpha,
        a1: -2 * cosW0,
        a2: 1 - alpha,
      };
    }
    case "highCut": {
      const alpha = sinW0 / (2 * q);
      return {
        b0: (1 - cosW0) / 2,
        b1: 1 - cosW0,
        b2: (1 - cosW0) / 2,
        a0: 1 + alpha,
        a1: -2 * cosW0,
        a2: 1 - alpha,
      };
    }
    default:
      return IDENTITY;
  }
}

/** |H(e^{jw})| одного biquad в дБ. */
export function bandMagnitudeDb(
  band: ParamBand,
  freq: number,
  sampleRate: number = EQ_RESPONSE_SAMPLE_RATE
): number {
  const c = coeffsFor(band, sampleRate);
  const omega = (2 * Math.PI * freq) / sampleRate;
  const cos1 = Math.cos(omega);
  const sin1 = Math.sin(omega);
  const cos2 = Math.cos(2 * omega);
  const sin2 = Math.sin(2 * omega);
  // z^{-1} = e^{-jw}: числитель и знаменатель как комплексные числа.
  const numRe = c.b0 + c.b1 * cos1 + c.b2 * cos2;
  const numIm = -(c.b1 * sin1 + c.b2 * sin2);
  const denRe = c.a0 + c.a1 * cos1 + c.a2 * cos2;
  const denIm = -(c.a1 * sin1 + c.a2 * sin2);
  const numAbs = Math.hypot(numRe, numIm);
  const denAbs = Math.hypot(denRe, denIm);
  if (denAbs < 1e-12) return 0;
  return 20 * Math.log10((numAbs / denAbs) || 1e-12);
}

/**
 |H(e^{jw})| каскада полос в дБ (последовательные фильтры перемножаются,
 в дБ — складываются).
 */
export function cascadeMagnitudeDb(
  bands: readonly ParamBand[] | undefined,
  freq: number,
  sampleRate: number = EQ_RESPONSE_SAMPLE_RATE
): number {
  if (!bands || bands.length === 0) return 0;
  let total = 0;
  for (const band of bands) {
    total += bandMagnitudeDb(band, freq, sampleRate);
  }
  return total;
}

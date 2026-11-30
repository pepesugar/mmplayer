/**
 * Format milliseconds into `m:ss` or `h:mm:ss` for tabular-nums display.
 */
export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "0:00";
  const totalSeconds = Math.floor(ms / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const secStr = seconds.toString().padStart(2, "0");

  if (hours > 0) {
    const minStr = minutes.toString().padStart(2, "0");
    return `${hours}:${minStr}:${secStr}`;
  }
  return `${minutes}:${secStr}`;
}

/**
 * Russian pluralization helper: pluralize(5, ["трек", "трека", "треков"]) -> "5 треков".
 */
export function pluralize(
  count: number,
  forms: readonly [one: string, few: string, many: string]
): string {
  const abs = Math.abs(count) % 100;
  const lastDigit = abs % 10;
  if (abs > 10 && abs < 20) return `${count} ${forms[2]}`;
  if (lastDigit > 1 && lastDigit < 5) return `${count} ${forms[1]}`;
  if (lastDigit === 1) return `${count} ${forms[0]}`;
  return `${count} ${forms[2]}`;
}

/**
 * Find the active lyric line index for a given playback position in milliseconds.
 */
export function findActiveLyricIndex(
  lines: ReadonlyArray<{ timeMs: number | null }>,
  positionMs: number
): number {
  let activeIndex = -1;
  for (let i = 0; i < lines.length; i += 1) {
    const t = lines[i].timeMs;
    if (t !== null && t <= positionMs) {
      activeIndex = i;
    } else if (t !== null && t > positionMs) {
      break;
    }
  }
  return activeIndex;
}

/**
 * Clamp a numeric value within [min, max].
 */
export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export interface AudioMetadataInput {
  codec?: string | null;
  format?: string | null;
  bitDepth?: number | null;
  sampleRate?: number | null;
  bitrateKbps?: number | null;
  channels?: number | null;
}

/**
 * Format sample rate in Hz to compact kHz string (e.g. 44100 -> "44.1kHz", 48000 -> "48kHz").
 */
export function formatSampleRate(hz: number | null | undefined): string | null {
  if (!hz || !Number.isFinite(hz) || hz <= 0) return null;
  const khz = Number((hz / 1000).toFixed(1));
  return `${khz}kHz`;
}

/**
 * Format channel count to human-readable channel mode ("Mono", "Stereo", "5.1", "7.1", "Nch").
 */
export function formatChannelMode(channels: number | null | undefined): string | null {
  if (!channels || !Number.isFinite(channels) || channels <= 0) return null;
  const count = Math.round(channels);
  if (count === 1) return "Mono";
  if (count === 2) return "Stereo";
  if (count === 6) return "5.1";
  if (count === 8) return "7.1";
  return `${count}ch`;
}

/**
 * Format track audio technical metadata for the fullscreen player badge, e.g.:
 * - "FLAC 16bit/44.1kHz · 950 kbps · Stereo"
 * - "MP3 320 kbps · 44.1kHz · Stereo"
 */
export function formatAudioMetadata(input: AudioMetadataInput): string {
  const codec = (input.codec || input.format || "").trim().toUpperCase();
  const bitDepth =
    input.bitDepth && Number.isFinite(input.bitDepth) && input.bitDepth > 0
      ? `${Math.round(input.bitDepth)}bit`
      : null;
  const sampleRate = formatSampleRate(input.sampleRate);
  const bitrate =
    input.bitrateKbps && Number.isFinite(input.bitrateKbps) && input.bitrateKbps > 0
      ? `${Math.round(input.bitrateKbps)} kbps`
      : null;
  const channels = formatChannelMode(input.channels);

  const parts: string[] = [];

  if (bitDepth && sampleRate) {
    parts.push(codec ? `${codec} ${bitDepth}/${sampleRate}` : `${bitDepth}/${sampleRate}`);
    if (bitrate) parts.push(bitrate);
  } else {
    if (codec) parts.push(codec);
    if (bitDepth) parts.push(bitDepth);
    if (bitrate) parts.push(bitrate);
    if (sampleRate) parts.push(sampleRate);
  }

  if (channels) parts.push(channels);

  return parts.join(" · ");
}

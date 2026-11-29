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

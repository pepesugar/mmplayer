import type { ArtistRef } from "$lib/types";

export interface VisibleArtists {
  /** Исполнители, отображаемые до чипа «+N». */
  shown: ArtistRef[];
  /** Сколько исполнителей скрыто за чипом «+N» (0 — чип не нужен). */
  hiddenCount: number;
}

/**
 * Разбивает список исполнителей на видимую часть и скрытую за чипом «+N».
 * В раскрытом состоянии возвращается весь список (hiddenCount = 0).
 * `maxVisible` меньше 1 трактуется как 1, чтобы строка всегда имела содержимое.
 */
export function visibleArtists(refs: ArtistRef[], maxVisible: number, expanded: boolean): VisibleArtists {
  if (refs.length === 0) {
    return { shown: [], hiddenCount: 0 };
  }
  if (expanded) {
    return { shown: refs, hiddenCount: 0 };
  }
  const requested = Math.floor(maxVisible);
  const limit = Math.min(requested < 1 ? 1 : requested, refs.length);
  const shown = refs.slice(0, limit);
  return { shown, hiddenCount: refs.length - shown.length };
}

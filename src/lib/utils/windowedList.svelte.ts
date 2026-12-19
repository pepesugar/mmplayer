/**
 * Постраничный («оконный») рендер длинных сеток карточек.
 *
 * Полная виртуализация CSS-grid с адаптивным числом колонок требует
 * измерения высоты строк, поэтому используется простая альтернатива:
 * рендерится только первых `limit` элементов, а при прокрутке близко
 * к концу списка лимит увеличивается на фиксированный шаг.
 */

/** Размер первой порции и шага расширения по умолчанию. */
export const WINDOW_INITIAL = 120;
export const WINDOW_STEP = 120;

/** Расстояние до конца прокрутки, на котором подгружается следующая порция. */
const EXPAND_MARGIN_PX = 480;

/** Окно рендера для одного списка/сетки. Экземпляр — на каждую сетку. */
export class WindowedList {
  limit = $state(0);

  constructor(
    private readonly step: number = WINDOW_STEP,
    private readonly initial: number = WINDOW_INITIAL
  ) {}

  /** Сбросить окно при смене содержимого списка. */
  reset(total: number): void {
    this.limit = Math.min(this.initial, Math.max(total, 0));
  }

  /** Увеличить лимит, если пользователь прокрутил близко к концу. */
  maybeExpand(el: HTMLElement | null, total: number): void {
    if (!el || this.limit >= total) return;
    const nearEnd =
      el.scrollTop + el.clientHeight >= el.scrollHeight - EXPAND_MARGIN_PX;
    if (nearEnd) {
      this.limit = Math.min(this.limit + this.step, total);
    }
  }

  /** Видимое подмножество элементов списка. */
  visible<T>(items: readonly T[]): T[] {
    return items.slice(0, this.limit);
  }
}

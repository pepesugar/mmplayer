/**
 * Автоскрытие полос прокрутки: ставит `data-scrolling="true"` на прокручиваемый
 * элемент во время скролла и снимает атрибут спустя `hideDelayMs` после
 * остановки. Совместно с CSS-правилами `:hover::-webkit-scrollbar-thumb` и
 * `[data-scrolling="true"]::-webkit-scrollbar-thumb` в `src/app.css` полоса
 * прокрутки скрыта в покое и появляется только при наведении или пролистывании.
 */

export const SCROLLBAR_HIDE_DELAY_MS = 900;
export const SCROLLING_ATTR = "data-scrolling";

interface AttrElement {
  setAttribute(name: string, value: string): void;
  removeAttribute(name: string): void;
}

function isAttrElement(value: unknown): value is AttrElement {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as AttrElement).setAttribute === "function" &&
    typeof (value as AttrElement).removeAttribute === "function"
  );
}

/**
 * Подключает глобальный passive capture-слушатель `scroll` к `target` (по
 * умолчанию `window`). Возвращает функцию отписки, которая снимает слушатель,
 * отменяет все активные таймеры и очищает атрибут `data-scrolling`.
 */
export function initAutoScrollbars(
  target: EventTarget | null | undefined = typeof window !== "undefined"
    ? window
    : null,
  hideDelayMs = SCROLLBAR_HIDE_DELAY_MS
): () => void {
  if (!target) return () => {};

  const timers = new Map<AttrElement, ReturnType<typeof setTimeout>>();

  const onScroll = (event: Event) => {
    const rawTarget = event.target;
    const el: unknown =
      typeof document !== "undefined" && rawTarget === document
        ? document.documentElement
        : rawTarget;

    if (!isAttrElement(el)) return;

    el.setAttribute(SCROLLING_ATTR, "true");

    const prevTimer = timers.get(el);
    if (prevTimer !== undefined) {
      clearTimeout(prevTimer);
    }

    const nextTimer = setTimeout(() => {
      el.removeAttribute(SCROLLING_ATTR);
      timers.delete(el);
    }, hideDelayMs);
    timers.set(el, nextTimer);
  };

  target.addEventListener("scroll", onScroll, { capture: true, passive: true });

  return () => {
    target.removeEventListener("scroll", onScroll, true);
    for (const [el, timer] of timers) {
      clearTimeout(timer);
      el.removeAttribute(SCROLLING_ATTR);
    }
    timers.clear();
  };
}

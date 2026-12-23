/**
 * Клавиатурная a11y-логика UI: roving focus для меню/радиогрупп/табов и
 * focus trap для диалогов. Чистые функции (nextRovingIndex, resolveTrapAction)
 * покрыты юнит-тестами; DOM-обёртки — тонкие действия Svelte.
 */

export type RovingKey =
  | "ArrowDown"
  | "ArrowUp"
  | "ArrowLeft"
  | "ArrowRight"
  | "Home"
  | "End";

/**
 * Следующий индекс при roving focus по линейному списку.
 * current = -1 означает «фокус вне списка» (например, ещё не ставился).
 */
export function nextRovingIndex(count: number, current: number, key: RovingKey): number {
  if (count <= 0) return -1;
  switch (key) {
    case "Home":
      return 0;
    case "End":
      return count - 1;
  }
  // Фокус вне списка (или за его пределами): стрелка «вниз/вправо» входит
  // в первый элемент, «вверх/влево» — в последний.
  const inList = current >= 0 && current < count;
  if (key === "ArrowDown" || key === "ArrowRight") {
    return inList ? (current + 1) % count : 0;
  }
  return inList ? (current - 1 + count) % count : count - 1;
}

export type TrapAction = "first" | "last" | null;

/**
 * Решение focus-trap на Tab (чистая функция).
 * activeIndex — позиция document.activeElement в списке фокусируемых, -1 = вне списка.
 * shift+Tab с первого элемента (или при фокусе вне диалога) → к последнему;
 * Tab с последнего → к первому; иначе — ничего не перехватываем.
 */
export function resolveTrapAction(
  activeIndex: number,
  count: number,
  shiftKey: boolean,
): TrapAction {
  if (count === 0) return null;
  if (shiftKey) {
    return activeIndex === 0 || activeIndex < 0 ? "last" : null;
  }
  return activeIndex === count - 1 ? "first" : null;
}

export interface RovingOptions {
  /** CSS-селектор элементов roving-списка ([role=menuitem], [role=radio], [role=tab]…). */
  selector: string;
  /** Какие стрелки работают: для меню/вертикальных списков — vertical, для табов — horizontal. */
  orientation?: "horizontal" | "vertical" | "both";
  /** Перенести фокус на выбранный/первый элемент при монтировании (для всплывающих меню). */
  focusOnMount?: boolean;
}

const KEY_BY_ORIENTATION: Record<NonNullable<RovingOptions["orientation"]>, RovingKey[]> = {
  horizontal: ["ArrowLeft", "ArrowRight", "Home", "End"],
  vertical: ["ArrowUp", "ArrowDown", "Home", "End"],
  both: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"],
};

/**
 * Svelte-действие: стрелки двигают фокус по элементам `selector` внутри node
 * (WAI-ARIA roving tabindex). Не управляет tabindex — фокус просто перемещается
 * по кнопкам (все они и так фокусируемы).
 */
export function rovingKeynav(node: HTMLElement, options: RovingOptions) {
  const orientation = options.orientation ?? "both";
  const keys = KEY_BY_ORIENTATION[orientation];

  function items(): HTMLElement[] {
    return Array.from(node.querySelectorAll<HTMLElement>(options.selector)).filter(
      (el) => !el.hasAttribute("disabled") && el.getClientRects().length > 0,
    );
  }

  function onKeydown(event: KeyboardEvent) {
    const key = event.key as RovingKey;
    if (!keys.includes(key)) return;
    const list = items();
    if (list.length === 0) return;
    const active = document.activeElement as HTMLElement | null;
    const current = active ? list.indexOf(active) : -1;
    const next = nextRovingIndex(list.length, current, key);
    event.preventDefault();
    event.stopPropagation();
    list[next]?.focus();
  }

  node.addEventListener("keydown", onKeydown);

  let cleanupMount: (() => void) | undefined;
  if (options.focusOnMount) {
    // Монтирование действия совпадает с появлением всплывающего меню/диалога.
    const raf = requestAnimationFrame(() => {
      const list = items();
      if (list.length === 0) return;
      const checked = list.find(
        (el) =>
          el.getAttribute("aria-checked") === "true" ||
          el.getAttribute("aria-selected") === "true",
      );
      (checked ?? list[0]).focus();
    });
    cleanupMount = () => cancelAnimationFrame(raf);
  }

  return {
    destroy() {
      node.removeEventListener("keydown", onKeydown);
      cleanupMount?.();
    },
  };
}

/** Focus trap для диалогов: Tab не уводит фокус за пределы root. */
export function trapTab(event: KeyboardEvent, root: HTMLElement | null) {
  if (!root || event.key !== "Tab") return;
  const focusable = root.querySelectorAll<HTMLElement>(
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
  );
  const count = focusable.length;
  if (count === 0) return;
  const active = document.activeElement as HTMLElement | null;
  const index = active ? Array.from(focusable).indexOf(active) : -1;
  const action = resolveTrapAction(index, count, event.shiftKey);
  if (action === "first") {
    event.preventDefault();
    focusable[0].focus();
  } else if (action === "last") {
    event.preventDefault();
    focusable[count - 1].focus();
  }
}

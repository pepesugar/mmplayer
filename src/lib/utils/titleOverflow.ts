/**
 * Утилиты для названий, которые не влезают в свою ячейку:
 * детект переполнения, расчёт дистанции/длительности marquee
 * и Svelte-действие, навешивающее классы и CSS-переменные.
 */

/** Порог переполнения в пикселях (погрешность субпиксельного рендера). */
const OVERFLOW_EPSILON = 1;

/** Переполнен ли контейнер: реальная ширина содержимого больше ширины ячейки. */
export function isTitleOverflowing(scrollWidth: number, clientWidth: number): boolean {
	return scrollWidth - clientWidth > OVERFLOW_EPSILON;
}

/** На сколько пикселей содержимое выходит за пределы ячейки. */
export function marqueeDistance(scrollWidth: number, clientWidth: number): number {
	return isTitleOverflowing(scrollWidth, clientWidth) ? scrollWidth - clientWidth : 0;
}

/**
 * Длительность полного прохода marquee. Скорость ~30 px/с,
 * минимум 4 с и максимум 20 с, чтобы очень длинные названия
 * не крулись бесконечно быстро.
 */
export function marqueeDuration(distancePx: number): number {
	if (distancePx <= 0) return 0;
	const seconds = Math.max(4, Math.min(20, distancePx / 30));
	return Math.round(seconds * 10) / 10;
}

interface TitleMarqueeOptions {
	/** Отключить поведение (для тестов/флагов). */
	disabled?: boolean;
}

/**
 * Svelte-действие для контейнера названия (flex/grid-ячейка):
 * - помечает контейнер классом `title-overflow`, если текст не влезает
 *   (CSS добавляет правый fade через mask-image);
 * - выставляет `--marquee-distance` и `--marquee-duration` для CSS-анимации
 *   прокрутки при наведении (см. `.title-overflow > .title-marquee` в app.css);
 * - следит за изменением размеров через ResizeObserver.
 *
 * Ожидаемая разметка:
 * `<div class="min-w-0 overflow-hidden whitespace-nowrap" use:titleMarquee>
 *    <span class="title-marquee">{text}</span>
 *  </div>`
 */
export function titleMarquee(node: HTMLElement, options?: TitleMarqueeOptions) {
	if (options?.disabled) return { destroy() {} };

	const update = () => {
		const inner = node.firstElementChild as HTMLElement | null;
		const overflowing = isTitleOverflowing(node.scrollWidth, node.clientWidth);
		node.classList.toggle("title-overflow", overflowing);
		if (overflowing) {
			const distance = marqueeDistance(node.scrollWidth, node.clientWidth);
			node.style.setProperty("--marquee-distance", `${distance}px`);
			node.style.setProperty("--marquee-duration", `${marqueeDuration(distance)}s`);
		} else {
			node.style.removeProperty("--marquee-distance");
			node.style.removeProperty("--marquee-duration");
		}
		void inner; // ширина считается по scrollWidth контейнера, inner нужен только разметке
	};

	update();

	let observer: ResizeObserver | null = null;
	if (typeof ResizeObserver !== "undefined") {
		observer = new ResizeObserver(update);
		observer.observe(node);
		const inner = node.firstElementChild;
		if (inner) observer.observe(inner);
	}

	return {
		destroy() {
			observer?.disconnect();
			node.classList.remove("title-overflow");
		}
	};
}

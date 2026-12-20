import { describe, expect, it } from "vitest";
import { isTitleOverflowing, marqueeDistance, marqueeDuration } from "./titleOverflow";

describe("isTitleOverflowing", () => {
	it("не переполнен, когда содержимое влезает", () => {
		expect(isTitleOverflowing(200, 200)).toBe(false);
		expect(isTitleOverflowing(198, 200)).toBe(false);
	});

	it("игнорирует субпиксельную погрешность", () => {
		expect(isTitleOverflowing(200.5, 200)).toBe(false);
	});

	it("переполнен, когда содержимое шире ячейки", () => {
		expect(isTitleOverflowing(250, 200)).toBe(true);
	});
});

describe("marqueeDistance", () => {
	it("возвращает 0 без переполнения", () => {
		expect(marqueeDistance(200, 200)).toBe(0);
	});

	it("возвращает лишние пиксели при переполнении", () => {
		expect(marqueeDistance(250, 200)).toBe(50);
	});
});

describe("marqueeDuration", () => {
	it("0 без переполнения", () => {
		expect(marqueeDuration(0)).toBe(0);
	});

	it("минимум 4 с для коротких хвостов", () => {
		expect(marqueeDuration(15)).toBe(4);
	});

	it("максимум 20 с для очень длинных названий", () => {
		expect(marqueeDuration(5000)).toBe(20);
	});

	it("считает ~30 px/с с округлением до 0.1", () => {
		expect(marqueeDuration(120)).toBe(4);
		expect(marqueeDuration(300)).toBe(10);
		expect(marqueeDuration(465)).toBe(15.5);
	});
});

import { describe, expect, it } from "vitest";
import { nextRovingIndex, resolveTrapAction } from "./focusA11y";

describe("nextRovingIndex", () => {
  it("на пустом списке возвращает -1", () => {
    expect(nextRovingIndex(0, -1, "ArrowDown")).toBe(-1);
    expect(nextRovingIndex(0, 0, "Home")).toBe(-1);
  });

  it("ArrowDown с -1 даёт первый элемент, дальше по кругу", () => {
    expect(nextRovingIndex(4, -1, "ArrowDown")).toBe(0);
    expect(nextRovingIndex(4, 0, "ArrowDown")).toBe(1);
    expect(nextRovingIndex(4, 3, "ArrowDown")).toBe(0);
  });

  it("ArrowUp с -1 даёт последний элемент, дальше по кругу", () => {
    expect(nextRovingIndex(4, -1, "ArrowUp")).toBe(3);
    expect(nextRovingIndex(4, 3, "ArrowUp")).toBe(2);
    expect(nextRovingIndex(4, 0, "ArrowUp")).toBe(3);
  });

  it("ArrowRight/ArrowLeft работают как горизонтальные стрелки", () => {
    expect(nextRovingIndex(3, -1, "ArrowRight")).toBe(0);
    expect(nextRovingIndex(3, -1, "ArrowLeft")).toBe(2);
    expect(nextRovingIndex(3, 2, "ArrowRight")).toBe(0);
  });

  it("Home/End дают крайние элементы", () => {
    expect(nextRovingIndex(5, 2, "Home")).toBe(0);
    expect(nextRovingIndex(5, 2, "End")).toBe(4);
  });

  it("out-of-range current зажимается", () => {
    expect(nextRovingIndex(3, 99, "ArrowDown")).toBe(0);
    expect(nextRovingIndex(3, 99, "ArrowUp")).toBe(2);
  });
});

describe("resolveTrapAction", () => {
  it("пустой список — ничего", () => {
    expect(resolveTrapAction(-1, 0, false)).toBeNull();
    expect(resolveTrapAction(0, 0, true)).toBeNull();
  });

  it("Tab с последнего элемента возвращает к первому", () => {
    expect(resolveTrapAction(2, 3, false)).toBe("first");
    expect(resolveTrapAction(1, 3, false)).toBeNull();
  });

  it("shift+Tab с первого элемента уводит к последнему", () => {
    expect(resolveTrapAction(0, 3, true)).toBe("last");
    expect(resolveTrapAction(2, 3, true)).toBeNull();
  });

  it("фокус вне диалога перехватывается в направлении обхода", () => {
    expect(resolveTrapAction(-1, 3, false)).toBeNull();
    expect(resolveTrapAction(-1, 3, true)).toBe("last");
  });
});

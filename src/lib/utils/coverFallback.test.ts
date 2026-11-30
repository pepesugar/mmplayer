import { describe, expect, it } from "vitest";
import { coverFallback, fallbackSrcFor } from "./coverFallback";
import { proceduralCoverUrl } from "$lib/api/libraryMapper";

type ErrorListener = (e: Event) => void;

/** Стаб img-узла: действие использует только addEventListener/removeEventListener/src/alt. */
function makeNode(alt: string) {
  const listeners = new Map<string, ErrorListener>();
  const node = {
    src: "asset://missing.jpg",
    alt,
    addEventListener(type: string, listener: ErrorListener) {
      listeners.set(type, listener);
    },
    removeEventListener(type: string) {
      listeners.delete(type);
    },
    dispatchError() {
      listeners.get("error")?.(new Event("error"));
    },
  };
  return Object.assign(node as unknown as HTMLImageElement, {
    dispatchError: node.dispatchError,
  });
}

describe("fallbackSrcFor", () => {
  it("prefers the explicit label, then alt, then a generic caption", () => {
    expect(fallbackSrcFor("Modal Soul", "Other")).toBe(proceduralCoverUrl("Modal Soul"));
    expect(fallbackSrcFor(undefined, "Кино")).toBe(proceduralCoverUrl("Кино"));
    expect(fallbackSrcFor(undefined, "")).toBe(proceduralCoverUrl("Обложка"));
  });
});

describe("coverFallback", () => {
  it("replaces src with the procedural cover when the image fails to load", () => {
    const img = makeNode("Modal Soul");
    const action = coverFallback(img, "Modal Soul");

    img.dispatchError();

    expect(img.src).toContain("data:image/svg+xml");
    action.destroy();
  });

  it("ignores repeated errors after the fallback is applied", () => {
    const img = makeNode("Album");
    const action = coverFallback(img, "Album");

    img.dispatchError();
    const fallbackSrc = img.src;
    img.dispatchError();

    expect(img.src).toBe(fallbackSrc);
    action.destroy();
  });

  it("re-arms the fallback after update() delivers a new label", () => {
    const img = makeNode("First");
    const action = coverFallback(img, "First");

    img.dispatchError();
    const firstFallback = img.src;

    // Новая обложка: защита снята, src выставлен напрямую — ошибки нет.
    action.update("Second");
    img.src = "asset://second.jpg";
    expect(img.src).toBe("asset://second.jpg");

    // Вторая обложка тоже битая — снова срабатывает заглушка (другой лейбл).
    img.dispatchError();
    expect(img.src).toContain("data:image/svg+xml");
    expect(img.src).not.toBe(firstFallback);
    action.destroy();
  });

  it("stops listening after destroy()", () => {
    const img = makeNode("Album");
    const action = coverFallback(img, "Album");
    action.destroy();

    img.dispatchError();
    expect(img.src).toBe("asset://missing.jpg");
  });
});

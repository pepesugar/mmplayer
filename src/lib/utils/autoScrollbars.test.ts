import { afterEach, describe, expect, it, vi } from "vitest";
import {
  initAutoScrollbars,
  SCROLLBAR_HIDE_DELAY_MS,
  SCROLLING_ATTR,
} from "./autoScrollbars";

interface MockAttrTarget {
  attrs: Map<string, string>;
  setAttribute(name: string, value: string): void;
  removeAttribute(name: string): void;
}

function makeMockElement(): MockAttrTarget {
  const attrs = new Map<string, string>();
  return {
    attrs,
    setAttribute(name: string, value: string) {
      attrs.set(name, value);
    },
    removeAttribute(name: string) {
      attrs.delete(name);
    },
  };
}

function makeMockBus() {
  let listener: ((event: Event) => void) | null = null;
  let capturedOptions: unknown = null;
  let removedCapture: unknown = null;

  const target = {
    addEventListener(type: string, fn: (event: Event) => void, opts?: unknown) {
      if (type === "scroll") {
        listener = fn;
        capturedOptions = opts;
      }
    },
    removeEventListener(type: string, fn: (event: Event) => void, opts?: unknown) {
      if (type === "scroll" && listener === fn) {
        listener = null;
        removedCapture = opts;
      }
    },
  } as unknown as EventTarget;

  return {
    target,
    dispatch(eventTarget: unknown) {
      listener?.({ target: eventTarget } as unknown as Event);
    },
    get listener() {
      return listener;
    },
    get capturedOptions() {
      return capturedOptions;
    },
    get removedCapture() {
      return removedCapture;
    },
  };
}

describe("initAutoScrollbars", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("ставит data-scrolling при прокрутке и снимает после задержки", () => {
    vi.useFakeTimers();
    const bus = makeMockBus();
    const el = makeMockElement();

    const cleanup = initAutoScrollbars(bus.target, 500);
    expect(bus.capturedOptions).toEqual({ capture: true, passive: true });

    bus.dispatch(el);
    expect(el.attrs.get(SCROLLING_ATTR)).toBe("true");

    vi.advanceTimersByTime(499);
    expect(el.attrs.get(SCROLLING_ATTR)).toBe("true");

    vi.advanceTimersByTime(1);
    expect(el.attrs.has(SCROLLING_ATTR)).toBe(false);

    cleanup();
    expect(bus.listener).toBeNull();
    expect(bus.removedCapture).toBe(true);
  });

  it("продлевает таймер при повторных событиях scroll и разделяет элементы", () => {
    vi.useFakeTimers();
    const bus = makeMockBus();
    const first = makeMockElement();
    const second = makeMockElement();

    const cleanup = initAutoScrollbars(bus.target);

    bus.dispatch(first);
    vi.advanceTimersByTime(600);
    bus.dispatch(first);
    bus.dispatch(second);

    vi.advanceTimersByTime(400);
    // Первый элемент продлил свой таймер (600 + 400 = 1000, но от второго скролла прошло лишь 400).
    expect(first.attrs.get(SCROLLING_ATTR)).toBe("true");
    expect(second.attrs.get(SCROLLING_ATTR)).toBe("true");

    vi.advanceTimersByTime(SCROLLBAR_HIDE_DELAY_MS - 400);
    expect(first.attrs.has(SCROLLING_ATTR)).toBe(false);
    expect(second.attrs.has(SCROLLING_ATTR)).toBe(false);

    cleanup();
  });

  it("безопасно игнорирует цели без setAttribute и очищает активные атрибуты при destroy", () => {
    vi.useFakeTimers();
    const bus = makeMockBus();
    const el = makeMockElement();

    const cleanup = initAutoScrollbars(bus.target, 1000);
    expect(() => bus.dispatch(null)).not.toThrow();
    expect(() => bus.dispatch({})).not.toThrow();

    bus.dispatch(el);
    expect(el.attrs.get(SCROLLING_ATTR)).toBe("true");

    cleanup();
    expect(el.attrs.has(SCROLLING_ATTR)).toBe(false);
  });
});

import { describe, expect, it } from "vitest";
import { visibleArtists } from "./artistOverflow";
import type { ArtistRef } from "$lib/types";

const a = (id: number, name: string): ArtistRef => ({ id, name });
const list = [a(1, "Alpha"), a(2, "Beta"), a(3, "Gamma"), a(4, "Delta"), a(5, "Epsilon")];

describe("visibleArtists", () => {
  it("shows the first N artists and hides the rest", () => {
    const { shown, hiddenCount } = visibleArtists(list, 2, false);
    expect(shown.map((x) => x.name)).toEqual(["Alpha", "Beta"]);
    expect(hiddenCount).toBe(3);
  });

  it("returns the full list when expanded", () => {
    const { shown, hiddenCount } = visibleArtists(list, 2, true);
    expect(shown).toBe(list);
    expect(hiddenCount).toBe(0);
  });

  it("does not need a chip when maxVisible covers the whole list", () => {
    const { shown, hiddenCount } = visibleArtists(list, 5, false);
    expect(shown).toStrictEqual(list);
    expect(hiddenCount).toBe(0);
    const small = [a(1, "Alpha")];
    expect(visibleArtists(small, 3, false)).toEqual({ shown: small, hiddenCount: 0 });
  });

  it("clamps maxVisible below 1 to a single visible artist", () => {
    const { shown, hiddenCount } = visibleArtists(list, 0, false);
    expect(shown.map((x) => x.name)).toEqual(["Alpha"]);
    expect(hiddenCount).toBe(4);
    expect(visibleArtists(list, -3, false).hiddenCount).toBe(4);
  });

  it("handles empty input", () => {
    expect(visibleArtists([], 3, false)).toEqual({ shown: [], hiddenCount: 0 });
    expect(visibleArtists([], 3, true)).toEqual({ shown: [], hiddenCount: 0 });
  });
});

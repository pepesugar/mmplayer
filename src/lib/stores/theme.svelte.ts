import { api } from "$lib/api/client";
import {
  extractAccentFromCoverUrl,
  getCachedCoverAccent,
  isRealAlbumCoverUrl,
} from "$lib/theme/coverAccent";
import {
  DEFAULT_SEED_HEX,
  applyM3Tokens,
  generateM3Tokens,
  type M3ColorTokens,
} from "$lib/theme/m3";
import type { DynamicColorScope, ThemeMode } from "$lib/types";

export type CoverAccentExtractor = (
  coverUrl: string | null | undefined
) => Promise<string | null>;

export class ThemeStore {
  mode = $state<ThemeMode>(api.loadThemeMode());
  dynamicScope = $state<DynamicColorScope>(api.loadDynamicColorScope());
  seedHex = $state<string>(DEFAULT_SEED_HEX);
  systemPrefersDark = $state<boolean>(
    typeof window !== "undefined"
      ? window.matchMedia("(prefers-color-scheme: dark)").matches
      : true
  );

  isDark = $derived(
    this.mode === "system" ? this.systemPrefersDark : this.mode === "dark"
  );

  tokens = $derived<M3ColorTokens>(
    generateM3Tokens(this.seedHex, this.isDark, this.dynamicScope)
  );

  private mediaCleanup: (() => void) | null = null;
  private seedRequestSeq = 0;
  private activeCoverUrl: string | null = null;

  init(): () => void {
    this.apply();
    if (typeof window !== "undefined") {
      const mql = window.matchMedia("(prefers-color-scheme: dark)");
      const onChange = (event: MediaQueryListEvent) => {
        this.systemPrefersDark = event.matches;
        this.apply();
      };
      mql.addEventListener("change", onChange);
      this.mediaCleanup = () => mql.removeEventListener("change", onChange);
      return () => {
        this.mediaCleanup?.();
        this.mediaCleanup = null;
      };
    }
    return () => {};
  }

  setMode(mode: ThemeMode): void {
    this.mode = mode;
    this.apply();
    void api.saveThemeMode(mode);
  }

  setDynamicScope(scope: DynamicColorScope): void {
    this.dynamicScope = scope;
    this.apply();
    void api.saveDynamicColorScope(scope);
  }

  setSeedHex(hex: string | null | undefined): void {
    this.seedRequestSeq += 1;
    this.activeCoverUrl = null;
    this.applySeedHex(hex);
  }

  /**
   * Updates the M3 theme seed color from a real album cover image.
   * When the album has no real cover (null or procedural SVG stub), or when
   * extraction fails / yields no chromatic color, keeps `fallbackHex`
   * (the generated album accent color).
   */
  async setSeedFromCover(
    coverUrl: string | null | undefined,
    fallbackHex: string | null | undefined,
    extractor: CoverAccentExtractor = extractAccentFromCoverUrl
  ): Promise<string> {
    const seq = ++this.seedRequestSeq;
    const fallback =
      fallbackHex && fallbackHex.startsWith("#")
        ? fallbackHex
        : DEFAULT_SEED_HEX;

    if (!isRealAlbumCoverUrl(coverUrl)) {
      this.activeCoverUrl = null;
      this.applySeedHex(fallback);
      return fallback;
    }

    if (extractor === extractAccentFromCoverUrl) {
      const cached = getCachedCoverAccent(coverUrl);
      if (cached !== undefined) {
        this.activeCoverUrl = coverUrl;
        const resolved = cached ?? fallback;
        this.applySeedHex(resolved);
        return resolved;
      }
    }

    const isSameCover = this.activeCoverUrl === coverUrl;
    this.activeCoverUrl = coverUrl;
    if (!isSameCover) {
      this.applySeedHex(fallback);
    }

    const extracted = await extractor(coverUrl);
    if (seq !== this.seedRequestSeq) {
      return this.seedHex;
    }

    const finalHex =
      extracted && extracted.startsWith("#") ? extracted : fallback;
    this.applySeedHex(finalHex);
    return finalHex;
  }

  apply(): void {
    applyM3Tokens(this.tokens, this.isDark);
  }

  private applySeedHex(hex: string | null | undefined): void {
    const next = hex && hex.startsWith("#") ? hex : DEFAULT_SEED_HEX;
    if (this.seedHex === next) return;
    this.seedHex = next;
    this.apply();
  }
}

export const themeStore = new ThemeStore();

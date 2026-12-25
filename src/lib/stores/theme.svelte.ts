import { api } from "$lib/api/client";
import {
  extractAccentFromCoverUrl,
  extractPaletteFromCoverUrl,
  getCachedCoverPalette,
  harmonizeAmbientPalette,
  isRealAlbumCoverUrl,
} from "$lib/theme/coverAccent";
import {
  DEFAULT_SEED_HEX,
  applyM3Tokens,
  generateM3Tokens,
  type M3ColorTokens,
} from "$lib/theme/m3";
import type {
  AmbientPalette,
  DynamicColorScope,
  ResolvedTheme,
  ThemeMode,
} from "$lib/types";

export type CoverAccentExtractor = (
  coverUrl: string | null | undefined
) => Promise<string | null>;

export class ThemeStore {
  mode = $state<ThemeMode>(api.loadThemeMode());
  dynamicScope = $state<DynamicColorScope>(api.loadDynamicColorScope());
  ambientBackground = $state<boolean>(api.loadAmbientBackground());
  seedHex = $state<string>(DEFAULT_SEED_HEX);
  ambientPalette = $state<AmbientPalette>(
    harmonizeAmbientPalette([], DEFAULT_SEED_HEX)
  );
  systemPrefersDark = $state<boolean>(
    typeof window !== "undefined"
      ? window.matchMedia("(prefers-color-scheme: dark)").matches
      : true
  );

  resolvedTheme = $derived<ResolvedTheme>(
    this.mode === "system"
      ? this.systemPrefersDark
        ? "dark"
        : "light"
      : this.mode
  );

  isOled = $derived(this.resolvedTheme === "oled");

  isDark = $derived(this.resolvedTheme !== "light");

  /** В теме OLED закреплён чистый белый акцент — окрашивание UI цветом обложки заблокировано. */
  dynamicColorLocked = $derived(this.isOled);

  tokens = $derived<M3ColorTokens>(
    generateM3Tokens(this.seedHex, this.resolvedTheme, this.dynamicScope)
  );

  private mediaCleanup: (() => void) | null = null;
  private seedRequestSeq = 0;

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
    if (this.dynamicColorLocked) return;
    this.dynamicScope = scope;
    this.apply();
    void api.saveDynamicColorScope(scope);
  }

  setAmbientBackground(enabled: boolean): void {
    this.ambientBackground = enabled;
    void api.saveAmbientBackground(enabled);
  }

  setSeedHex(hex: string | null | undefined): void {
    this.seedRequestSeq += 1;
    const next = hex && hex.startsWith("#") ? hex : DEFAULT_SEED_HEX;
    this.ambientPalette = harmonizeAmbientPalette([], next);
    this.applySeedHex(next);
  }

  /**
   * Updates the M3 theme seed color and the 3-color fullscreen ambient palette
   * from a real album cover image.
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
      this.ambientPalette = harmonizeAmbientPalette([], fallback);
      this.applySeedHex(fallback);
      return fallback;
    }

    if (extractor === extractAccentFromCoverUrl) {
      const cached = getCachedCoverPalette(coverUrl);
      if (cached !== undefined) {
        const resolved = cached?.[0] ?? fallback;
        this.ambientPalette = harmonizeAmbientPalette(cached, fallback);
        this.applySeedHex(resolved);
        return resolved;
      }

      const extractedPalette = await extractPaletteFromCoverUrl(coverUrl);
      if (seq !== this.seedRequestSeq) {
        return this.seedHex;
      }

      const finalHex = extractedPalette?.[0] ?? fallback;
      this.ambientPalette = harmonizeAmbientPalette(extractedPalette, fallback);
      this.applySeedHex(finalHex);
      return finalHex;
    }

    const extracted = await extractor(coverUrl);
    if (seq !== this.seedRequestSeq) {
      return this.seedHex;
    }

    const finalHex =
      extracted && extracted.startsWith("#") ? extracted : fallback;
    this.ambientPalette = harmonizeAmbientPalette(
      extracted && extracted.startsWith("#") ? [extracted] : [],
      fallback
    );
    this.applySeedHex(finalHex);
    return finalHex;
  }

  apply(): void {
    applyM3Tokens(this.tokens, this.resolvedTheme);
  }

  private applySeedHex(hex: string | null | undefined): void {
    const next = hex && hex.startsWith("#") ? hex : DEFAULT_SEED_HEX;
    if (this.seedHex === next) return;
    this.seedHex = next;
    if (!this.isOled) {
      this.apply();
    }
  }
}

export const themeStore = new ThemeStore();

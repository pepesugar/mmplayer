import { api } from "$lib/api/client";
import {
  extractAccentFromCoverUrl,
  extractPaletteFromCoverUrl,
  getCachedCoverAccent,
  getCachedCoverPalette,
  harmonizeAmbientPalette,
  isRealAlbumCoverUrl,
  type CoverAccentLoadOptions,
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
  coverUrl: string | null | undefined,
  options?: CoverAccentLoadOptions
) => Promise<string | null>;

const defaultCoverAccentExtractor: CoverAccentExtractor = (
  coverUrl,
  options
) => extractAccentFromCoverUrl(coverUrl, undefined, options);

const PREFETCH_DELAY_MS = 120;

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
  private activeExtractionAbort: AbortController | null = null;
  private prefetchTimer: ReturnType<typeof setTimeout> | null = null;
  private prefetchAbort: AbortController | null = null;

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
        this.cancelPendingExtractions();
      };
    }
    return () => {
      this.cancelPendingExtractions();
    };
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
    this.abortActiveExtraction();
    const next = hex && hex.startsWith("#") ? hex : DEFAULT_SEED_HEX;
    this.ambientPalette = harmonizeAmbientPalette([], next);
    this.applySeedHex(next);
  }

  /**
   * Updates the M3 theme seed color and the 3-color fullscreen ambient palette
   * from a real album cover image. Aborts any superseded in-flight cover load
   * so rapid track skipping does not pile up image decodes or QuantizerCelebi
   * runs.
   * When the album has no real cover (null or procedural SVG stub), or when
   * extraction fails / yields no chromatic color, keeps `fallbackHex`
   * (the generated album accent color).
   */
  async setSeedFromCover(
    coverUrl: string | null | undefined,
    fallbackHex: string | null | undefined,
    extractor: CoverAccentExtractor = defaultCoverAccentExtractor
  ): Promise<string> {
    const seq = ++this.seedRequestSeq;
    this.abortActiveExtraction();

    const fallback =
      fallbackHex && fallbackHex.startsWith("#")
        ? fallbackHex
        : DEFAULT_SEED_HEX;

    if (!isRealAlbumCoverUrl(coverUrl)) {
      this.ambientPalette = harmonizeAmbientPalette([], fallback);
      this.applySeedHex(fallback);
      return fallback;
    }

    if (extractor === defaultCoverAccentExtractor) {
      const cached = getCachedCoverPalette(coverUrl);
      if (cached !== undefined) {
        const resolved = cached?.[0] ?? fallback;
        this.ambientPalette = harmonizeAmbientPalette(cached, fallback);
        this.applySeedHex(resolved);
        return resolved;
      }

      const controller = new AbortController();
      this.activeExtractionAbort = controller;

      let extractedPalette: string[] | null;
      try {
        extractedPalette = await extractPaletteFromCoverUrl(
          coverUrl,
          undefined,
          { signal: controller.signal }
        );
      } catch {
        extractedPalette = null;
      } finally {
        if (this.activeExtractionAbort === controller) {
          this.activeExtractionAbort = null;
        }
      }

      if (seq !== this.seedRequestSeq || controller.signal.aborted) {
        return this.seedHex;
      }

      const finalHex = extractedPalette?.[0] ?? fallback;
      this.ambientPalette = harmonizeAmbientPalette(extractedPalette, fallback);
      this.applySeedHex(finalHex);
      return finalHex;
    }

    const controller = new AbortController();
    this.activeExtractionAbort = controller;

    let extracted: string | null;
    try {
      extracted = await extractor(coverUrl, { signal: controller.signal });
    } catch {
      extracted = null;
    } finally {
      if (this.activeExtractionAbort === controller) {
        this.activeExtractionAbort = null;
      }
    }

    if (seq !== this.seedRequestSeq || controller.signal.aborted) {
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

  /**
   * Warms the cover accent cache for an upcoming track after a short debounce so
   * the next track switch resolves synchronously without re-quantizing.
   */
  prefetchCover(
    coverUrl: string | null | undefined,
    extractor: CoverAccentExtractor = defaultCoverAccentExtractor,
    delayMs = PREFETCH_DELAY_MS
  ): void {
    this.cancelPrefetch();

    if (!isRealAlbumCoverUrl(coverUrl)) {
      return;
    }

    if (
      extractor === defaultCoverAccentExtractor &&
      getCachedCoverAccent(coverUrl) !== undefined
    ) {
      return;
    }

    const run = () => {
      this.prefetchTimer = null;
      const controller = new AbortController();
      this.prefetchAbort = controller;
      void Promise.resolve(
        extractor(coverUrl, { signal: controller.signal })
      )
        .catch(() => null)
        .finally(() => {
          if (this.prefetchAbort === controller) {
            this.prefetchAbort = null;
          }
        });
    };

    if (delayMs <= 0) {
      run();
    } else {
      this.prefetchTimer = setTimeout(run, delayMs);
    }
  }

  cancelPendingExtractions(): void {
    this.abortActiveExtraction();
    this.cancelPrefetch();
  }

  apply(): void {
    applyM3Tokens(this.tokens, this.resolvedTheme);
  }

  private abortActiveExtraction(): void {
    if (this.activeExtractionAbort) {
      this.activeExtractionAbort.abort();
      this.activeExtractionAbort = null;
    }
  }

  private cancelPrefetch(): void {
    if (this.prefetchTimer !== null) {
      clearTimeout(this.prefetchTimer);
      this.prefetchTimer = null;
    }
    if (this.prefetchAbort) {
      this.prefetchAbort.abort();
      this.prefetchAbort = null;
    }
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

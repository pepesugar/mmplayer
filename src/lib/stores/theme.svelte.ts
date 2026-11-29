import { api } from "$lib/api/client";
import {
  DEFAULT_SEED_HEX,
  applyM3Tokens,
  generateM3Tokens,
  type M3ColorTokens,
} from "$lib/theme/m3";
import type { DynamicColorScope, ThemeMode } from "$lib/types";

class ThemeStore {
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
    const next = hex && hex.startsWith("#") ? hex : DEFAULT_SEED_HEX;
    if (this.seedHex === next) return;
    this.seedHex = next;
    this.apply();
  }

  apply(): void {
    applyM3Tokens(this.tokens, this.isDark);
  }
}

export const themeStore = new ThemeStore();

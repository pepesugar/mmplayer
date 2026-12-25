import {
  Hct,
  MaterialDynamicColors,
  SchemeTonalSpot,
  argbFromHex,
  hexFromArgb,
} from "@material/material-color-utilities";

import type { DynamicColorScope, ResolvedTheme } from "$lib/types";

export const DEFAULT_SEED_HEX = "#8C7AE6";
/** Чистый белый акцент для монохромной OLED-темы в духе TIDAL. */
export const OLED_ACCENT_HEX = "#FFFFFF";

export interface M3ColorTokens {
  background: string;
  primary: string;
  onPrimary: string;
  primaryContainer: string;
  onPrimaryContainer: string;
  secondary: string;
  onSecondary: string;
  secondaryContainer: string;
  onSecondaryContainer: string;
  tertiary: string;
  onTertiary: string;
  tertiaryContainer: string;
  onTertiaryContainer: string;
  error: string;
  onError: string;
  errorContainer: string;
  onErrorContainer: string;
  surface: string;
  surfaceDim: string;
  surfaceBright: string;
  surfaceContainerLowest: string;
  surfaceContainerLow: string;
  surfaceContainer: string;
  surfaceContainerHigh: string;
  surfaceContainerHighest: string;
  onSurface: string;
  onSurfaceVariant: string;
  outline: string;
  outlineVariant: string;
  scrim: string;
  shadow: string;
  inverseSurface: string;
  inverseOnSurface: string;
  inversePrimary: string;
  miniPlayerSurface: string;
  islandBorder: string;
  miniPlayerBorder: string;
}

function normalizeResolvedTheme(theme: boolean | ResolvedTheme): ResolvedTheme {
  if (typeof theme === "boolean") {
    return theme ? "dark" : "light";
  }
  return theme;
}

/**
 * Generates an official Material Design 3 palette from a seed hex via Google's
 * HCT color space, paired with a crisp desktop surface hierarchy:
 * - light / dark: dynamic album accent (or full Material You surfaces)
 * - oled: true-black TIDAL-inspired hierarchy with locked pure-white accent
 */
export function generateM3Tokens(
  seedHex: string,
  theme: boolean | ResolvedTheme,
  scope: DynamicColorScope = "accent",
  contrastLevel = 0
): M3ColorTokens {
  const resolved = normalizeResolvedTheme(theme);
  const isOled = resolved === "oled";
  const isDark = resolved !== "light";

  if (isOled) {
    return {
      primary: OLED_ACCENT_HEX,
      onPrimary: "#000000",
      primaryContainer: "#26262C",
      onPrimaryContainer: "#FFFFFF",
      secondary: "#D4D4DC",
      onSecondary: "#0A0A0D",
      secondaryContainer: "#1D1D22",
      onSecondaryContainer: "#FFFFFF",
      tertiary: "#B8B8C4",
      onTertiary: "#0A0A0D",
      tertiaryContainer: "#232329",
      onTertiaryContainer: "#F5F5F7",
      error: "#F2B8B5",
      onError: "#601410",
      errorContainer: "#8C1D18",
      onErrorContainer: "#F9DEDC",
      background: "#000000",
      surface: "#000000",
      surfaceDim: "#000000",
      surfaceBright: "#242429",
      surfaceContainerLowest: "#000000",
      surfaceContainerLow: "#070709",
      surfaceContainer: "#0E0E11",
      surfaceContainerHigh: "#16161B",
      surfaceContainerHighest: "#202026",
      onSurface: "#F5F5F7",
      onSurfaceVariant: "#9A9AA4",
      outline: "rgba(255, 255, 255, 0.20)",
      outlineVariant: "rgba(255, 255, 255, 0.09)",
      scrim: "#000000",
      shadow: "#000000",
      inverseSurface: "#F5F5F7",
      inverseOnSurface: "#0A0A0D",
      inversePrimary: "#111114",
      miniPlayerSurface: "#08080A",
      islandBorder: "rgba(255, 255, 255, 0.08)",
      miniPlayerBorder: "rgba(255, 255, 255, 0.11)",
    };
  }

  let argb: number;
  try {
    argb = argbFromHex(seedHex);
  } catch {
    argb = argbFromHex(DEFAULT_SEED_HEX);
  }

  const scheme = new SchemeTonalSpot(Hct.fromInt(argb), isDark, contrastLevel);
  const c = MaterialDynamicColors;

  const dynamicAccents = {
    primary: hexFromArgb(c.primary.getArgb(scheme)),
    onPrimary: hexFromArgb(c.onPrimary.getArgb(scheme)),
    primaryContainer: hexFromArgb(c.primaryContainer.getArgb(scheme)),
    onPrimaryContainer: hexFromArgb(c.onPrimaryContainer.getArgb(scheme)),
    secondary: hexFromArgb(c.secondary.getArgb(scheme)),
    onSecondary: hexFromArgb(c.onSecondary.getArgb(scheme)),
    secondaryContainer: hexFromArgb(c.secondaryContainer.getArgb(scheme)),
    onSecondaryContainer: hexFromArgb(c.onSecondaryContainer.getArgb(scheme)),
    tertiary: hexFromArgb(c.tertiary.getArgb(scheme)),
    onTertiary: hexFromArgb(c.onTertiary.getArgb(scheme)),
    tertiaryContainer: hexFromArgb(c.tertiaryContainer.getArgb(scheme)),
    onTertiaryContainer: hexFromArgb(c.onTertiaryContainer.getArgb(scheme)),
    error: hexFromArgb(c.error.getArgb(scheme)),
    onError: hexFromArgb(c.onError.getArgb(scheme)),
    errorContainer: hexFromArgb(c.errorContainer.getArgb(scheme)),
    onErrorContainer: hexFromArgb(c.onErrorContainer.getArgb(scheme)),
    scrim: "#000000",
    shadow: "#000000",
    inverseSurface: hexFromArgb(c.inverseSurface.getArgb(scheme)),
    inverseOnSurface: hexFromArgb(c.inverseOnSurface.getArgb(scheme)),
    inversePrimary: hexFromArgb(c.inversePrimary.getArgb(scheme)),
  };

  if (scope === "full") {
    const surfaceLowest = hexFromArgb(c.surfaceContainerLowest.getArgb(scheme));
    const surfaceLow = hexFromArgb(c.surfaceContainerLow.getArgb(scheme));
    const surfaceContainer = hexFromArgb(c.surfaceContainer.getArgb(scheme));
    const surfaceHigh = hexFromArgb(c.surfaceContainerHigh.getArgb(scheme));
    const surfaceHighest = hexFromArgb(c.surfaceContainerHighest.getArgb(scheme));

    return {
      ...dynamicAccents,
      background: isDark ? surfaceLowest : surfaceHighest,
      surface: isDark ? surfaceLow : hexFromArgb(c.surface.getArgb(scheme)),
      surfaceDim: hexFromArgb(c.surfaceDim.getArgb(scheme)),
      surfaceBright: hexFromArgb(c.surfaceBright.getArgb(scheme)),
      surfaceContainerLowest: surfaceLowest,
      surfaceContainerLow: surfaceLow,
      surfaceContainer,
      surfaceContainerHigh: surfaceHigh,
      surfaceContainerHighest: surfaceHighest,
      onSurface: hexFromArgb(c.onSurface.getArgb(scheme)),
      onSurfaceVariant: hexFromArgb(c.onSurfaceVariant.getArgb(scheme)),
      outline: isDark ? "rgba(255, 255, 255, 0.16)" : "rgba(15, 23, 42, 0.18)",
      outlineVariant: isDark
        ? "rgba(255, 255, 255, 0.08)"
        : "rgba(15, 23, 42, 0.09)",
      miniPlayerSurface: surfaceHigh,
      islandBorder: isDark
        ? "rgba(255, 255, 255, 0.07)"
        : "rgba(15, 23, 42, 0.08)",
      miniPlayerBorder: isDark
        ? "rgba(255, 255, 255, 0.09)"
        : "rgba(15, 23, 42, 0.1)",
    };
  }

  if (isDark) {
    return {
      ...dynamicAccents,
      background: "#0D0F12",
      surface: "#13161B",
      surfaceDim: "#0D0F12",
      surfaceBright: "#2A303B",
      surfaceContainerLowest: "#0D0F12",
      surfaceContainerLow: "#13161B",
      surfaceContainer: "#191D24",
      surfaceContainerHigh: "#222730",
      surfaceContainerHighest: "#2B313C",
      onSurface: "#E8ECF2",
      onSurfaceVariant: "#9CA3B2",
      outline: "rgba(255, 255, 255, 0.16)",
      outlineVariant: "rgba(255, 255, 255, 0.07)",
      miniPlayerSurface: "#1C2029",
      islandBorder: "rgba(255, 255, 255, 0.06)",
      miniPlayerBorder: "rgba(255, 255, 255, 0.08)",
    };
  }

  return {
    ...dynamicAccents,
    background: "#ECEFF4",
    surface: "#F7F9FC",
    surfaceDim: "#E5E9F0",
    surfaceBright: "#FFFFFF",
    surfaceContainerLowest: "#FFFFFF",
    surfaceContainerLow: "#F3F5F9",
    surfaceContainer: "#FFFFFF",
    surfaceContainerHigh: "#E9EDF4",
    surfaceContainerHighest: "#DFE4EE",
    onSurface: "#161922",
    onSurfaceVariant: "#5A6275",
    outline: "rgba(15, 23, 42, 0.18)",
    outlineVariant: "rgba(15, 23, 42, 0.08)",
    miniPlayerSurface: "#EEF1F7",
    islandBorder: "rgba(15, 23, 42, 0.08)",
    miniPlayerBorder: "rgba(15, 23, 42, 0.1)",
  };
}

const TOKEN_TO_CSS_VAR: Record<keyof M3ColorTokens, string> = {
  background: "--md-sys-color-background",
  primary: "--md-sys-color-primary",
  onPrimary: "--md-sys-color-on-primary",
  primaryContainer: "--md-sys-color-primary-container",
  onPrimaryContainer: "--md-sys-color-on-primary-container",
  secondary: "--md-sys-color-secondary",
  onSecondary: "--md-sys-color-on-secondary",
  secondaryContainer: "--md-sys-color-secondary-container",
  onSecondaryContainer: "--md-sys-color-on-secondary-container",
  tertiary: "--md-sys-color-tertiary",
  onTertiary: "--md-sys-color-on-tertiary",
  tertiaryContainer: "--md-sys-color-tertiary-container",
  onTertiaryContainer: "--md-sys-color-on-tertiary-container",
  error: "--md-sys-color-error",
  onError: "--md-sys-color-on-error",
  errorContainer: "--md-sys-color-error-container",
  onErrorContainer: "--md-sys-color-on-error-container",
  surface: "--md-sys-color-surface",
  surfaceDim: "--md-sys-color-surface-dim",
  surfaceBright: "--md-sys-color-surface-bright",
  surfaceContainerLowest: "--md-sys-color-surface-container-lowest",
  surfaceContainerLow: "--md-sys-color-surface-container-low",
  surfaceContainer: "--md-sys-color-surface-container",
  surfaceContainerHigh: "--md-sys-color-surface-container-high",
  surfaceContainerHighest: "--md-sys-color-surface-container-highest",
  onSurface: "--md-sys-color-on-surface",
  onSurfaceVariant: "--md-sys-color-on-surface-variant",
  outline: "--md-sys-color-outline",
  outlineVariant: "--md-sys-color-outline-variant",
  scrim: "--md-sys-color-scrim",
  shadow: "--md-sys-color-shadow",
  inverseSurface: "--md-sys-color-inverse-surface",
  inverseOnSurface: "--md-sys-color-inverse-on-surface",
  inversePrimary: "--md-sys-color-inverse-primary",
  miniPlayerSurface: "--md-sys-color-mini-player",
  islandBorder: "--md-sys-color-island-border",
  miniPlayerBorder: "--md-sys-color-mini-player-border",
};

/**
 * Applies M3 tokens to the given root element (defaults to document.documentElement).
 */
export function applyM3Tokens(
  tokens: M3ColorTokens,
  theme: boolean | ResolvedTheme,
  root: HTMLElement | null = typeof document !== "undefined"
    ? document.documentElement
    : null
): void {
  if (!root) return;
  const resolved = normalizeResolvedTheme(theme);
  const isDark = resolved !== "light";
  for (const [key, cssVar] of Object.entries(TOKEN_TO_CSS_VAR) as Array<
    [keyof M3ColorTokens, string]
  >) {
    root.style.setProperty(cssVar, tokens[key]);
  }
  root.dataset.theme = resolved;
  root.style.colorScheme = isDark ? "dark" : "light";
}

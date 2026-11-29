import {
  Hct,
  MaterialDynamicColors,
  SchemeTonalSpot,
  argbFromHex,
  hexFromArgb,
} from "@material/material-color-utilities";

export const DEFAULT_SEED_HEX = "#8C7AE6";

export interface M3ColorTokens {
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
}

/**
 * Generates an official Material Design 3 Tonal Spot color palette
 * from a seed hex color using Google's HCT color space.
 */
export function generateM3Tokens(
  seedHex: string,
  isDark: boolean,
  contrastLevel = 0
): M3ColorTokens {
  let argb: number;
  try {
    argb = argbFromHex(seedHex);
  } catch {
    argb = argbFromHex(DEFAULT_SEED_HEX);
  }

  const scheme = new SchemeTonalSpot(Hct.fromInt(argb), isDark, contrastLevel);
  const c = MaterialDynamicColors;

  return {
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
    surface: hexFromArgb(c.surface.getArgb(scheme)),
    surfaceDim: hexFromArgb(c.surfaceDim.getArgb(scheme)),
    surfaceBright: hexFromArgb(c.surfaceBright.getArgb(scheme)),
    surfaceContainerLowest: hexFromArgb(
      c.surfaceContainerLowest.getArgb(scheme)
    ),
    surfaceContainerLow: hexFromArgb(c.surfaceContainerLow.getArgb(scheme)),
    surfaceContainer: hexFromArgb(c.surfaceContainer.getArgb(scheme)),
    surfaceContainerHigh: hexFromArgb(c.surfaceContainerHigh.getArgb(scheme)),
    surfaceContainerHighest: hexFromArgb(
      c.surfaceContainerHighest.getArgb(scheme)
    ),
    onSurface: hexFromArgb(c.onSurface.getArgb(scheme)),
    onSurfaceVariant: hexFromArgb(c.onSurfaceVariant.getArgb(scheme)),
    outline: hexFromArgb(c.outline.getArgb(scheme)),
    outlineVariant: hexFromArgb(c.outlineVariant.getArgb(scheme)),
    scrim: hexFromArgb(c.scrim.getArgb(scheme)),
    shadow: hexFromArgb(c.shadow.getArgb(scheme)),
    inverseSurface: hexFromArgb(c.inverseSurface.getArgb(scheme)),
    inverseOnSurface: hexFromArgb(c.inverseOnSurface.getArgb(scheme)),
    inversePrimary: hexFromArgb(c.inversePrimary.getArgb(scheme)),
  };
}

const TOKEN_TO_CSS_VAR: Record<keyof M3ColorTokens, string> = {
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
};

/**
 * Applies M3 tokens to the given root element (defaults to document.documentElement).
 */
export function applyM3Tokens(
  tokens: M3ColorTokens,
  isDark: boolean,
  root: HTMLElement | null = typeof document !== "undefined"
    ? document.documentElement
    : null
): void {
  if (!root) return;
  for (const [key, cssVar] of Object.entries(TOKEN_TO_CSS_VAR) as Array<
    [keyof M3ColorTokens, string]
  >) {
    root.style.setProperty(cssVar, tokens[key]);
  }
  root.dataset.theme = isDark ? "dark" : "light";
  root.style.colorScheme = isDark ? "dark" : "light";
}

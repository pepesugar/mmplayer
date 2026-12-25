import type { DynamicColorScope, ThemeMode } from "$lib/types";

export type DarkThemeVariant = "dark" | "oled";

export interface DarkThemeSubmenuOption {
  value: DarkThemeVariant;
  label: string;
  description: string;
  icon: string;
}

export const DARK_SUBMENU_OPTIONS: readonly DarkThemeSubmenuOption[] = [
  {
    value: "dark",
    label: "Тёмный",
    description: "Графитовая палитра M3",
    icon: "dark_mode",
  },
  {
    value: "oled",
    label: "OLED",
    description: "Чистый чёрный · ледяной циан",
    icon: "contrast",
  },
];

export const OLED_DYNAMIC_COLOR_LOCKED_MESSAGE =
  "Окрашивание цветом активного альбома недоступно в теме OLED";

export function isDarkFamilyMode(mode: ThemeMode): boolean {
  return mode === "dark" || mode === "oled";
}

export function getDarkSegmentLabel(mode: ThemeMode): string {
  return mode === "oled" ? "OLED" : "темный";
}

export function getThemeModeDescription(mode: ThemeMode): string {
  if (mode === "oled") {
    return "Глубокий чёрный OLED-интерфейс в духе TIDAL с фиксированным акцентом ледяного циана.";
  }
  return "Выбор светлой, тёмной (включая OLED) или системной цветовой схемы интерфейса.";
}

export function getDynamicColorDescription(
  scope: DynamicColorScope,
  isOled: boolean
): string {
  if (isOled) {
    return "В теме OLED закреплён фирменный акцент ледяного циана — адаптивное окрашивание обложкой отключено.";
  }
  return scope === "full"
    ? "Вся палитра поверхностей и фонов тонируется под обложку текущего трека (Material You)."
    : "Фоны и карточки остаются нейтральными, цветом обложки окрашиваются только акцентные элементы.";
}

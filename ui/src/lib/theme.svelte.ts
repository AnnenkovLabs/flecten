import {
  DEFAULT_THEME,
  THEME_COLOR_SLOTS,
  THEME_DEFAULT_COLORS,
  THEME_IDS,
  type ThemeColorOverrides,
  type ThemeColorSlot,
  type ThemeColorsByTheme,
  type ThemeId,
  ThemeIdSchema,
} from "../../../shared/theme";
import {
  deriveThemeVariables,
  MANAGED_THEME_CSS_VARS,
  parseHexColor,
} from "./themes/color-math";

export const THEME_STORAGE_KEY = "flecten.theme";
export const PRISM_OPTIONS_STORAGE_KEY = "flecten.theme.prism";
export const THEME_COLORS_STORAGE_KEY = "flecten.theme.colors";

export interface PrismThemeOptions {
  companions: boolean;
  shaders: boolean;
}

const DEFAULT_PRISM_OPTIONS: PrismThemeOptions = {
  companions: true,
  shaders: true,
};

function readStorage(key: string): string | null {
  try {
    return globalThis.localStorage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  try {
    globalThis.localStorage?.setItem(key, value);
  } catch {
    // A blocked profile store still allows switching themes in the current window.
  }
}

export function parseTheme(raw: unknown): ThemeId {
  const parsed = ThemeIdSchema.safeParse(raw);
  return parsed.success ? parsed.data : DEFAULT_THEME;
}

function parsePrismOptions(raw: string | null): PrismThemeOptions {
  if (!raw) return { ...DEFAULT_PRISM_OPTIONS };
  try {
    const parsed: unknown = JSON.parse(raw);
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const rec = parsed as Record<string, unknown>;
      return {
        companions: typeof rec.companions === "boolean" ? rec.companions : true,
        shaders: typeof rec.shaders === "boolean" ? rec.shaders : true,
      };
    }
  } catch {
    // Corrupted options fall back to defaults.
  }
  return { ...DEFAULT_PRISM_OPTIONS };
}

function parseThemeColors(raw: string | null): ThemeColorsByTheme {
  if (!raw) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const record = parsed as Record<string, unknown>;
    const result: ThemeColorsByTheme = {};
    for (const themeId of THEME_IDS) {
      const entry = record[themeId];
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) continue;
      const slotRecord = entry as Record<string, unknown>;
      const cleaned: ThemeColorOverrides = {};
      for (const slot of THEME_COLOR_SLOTS) {
        const normalized = parseHexColor(slotRecord[slot]);
        if (normalized && normalized !== THEME_DEFAULT_COLORS[themeId][slot]) {
          cleaned[slot] = normalized;
        }
      }
      if (Object.keys(cleaned).length > 0) result[themeId] = cleaned;
    }
    return result;
  } catch {
    return {};
  }
}

export const themeState = $state<{
  current: ThemeId;
  prism: PrismThemeOptions;
  colors: ThemeColorsByTheme;
}>({
  current: parseTheme(readStorage(THEME_STORAGE_KEY)),
  prism: parsePrismOptions(readStorage(PRISM_OPTIONS_STORAGE_KEY)),
  colors: parseThemeColors(readStorage(THEME_COLORS_STORAGE_KEY)),
});

function persistThemeColors(): void {
  writeStorage(THEME_COLORS_STORAGE_KEY, JSON.stringify(themeState.colors));
}

export function themeColorOverrides(theme: ThemeId = themeState.current): ThemeColorOverrides {
  return themeState.colors[theme] ?? {};
}

export function themeColorValue(slot: ThemeColorSlot, theme: ThemeId = themeState.current): string {
  return themeState.colors[theme]?.[slot] ?? THEME_DEFAULT_COLORS[theme][slot];
}

export function hasCustomThemeColors(theme: ThemeId = themeState.current): boolean {
  const overrides = themeState.colors[theme];
  return Boolean(overrides && Object.keys(overrides).length > 0);
}

export function setThemeColor(
  slot: ThemeColorSlot,
  value: string,
  theme: ThemeId = themeState.current,
): boolean {
  const normalized = parseHexColor(value);
  if (!normalized) return false;
  const current = { ...(themeState.colors[theme] ?? {}) };
  if (normalized === THEME_DEFAULT_COLORS[theme][slot]) {
    delete current[slot];
  } else {
    current[slot] = normalized;
  }
  const next: ThemeColorsByTheme = { ...themeState.colors };
  if (Object.keys(current).length === 0) delete next[theme];
  else next[theme] = current;
  themeState.colors = next;
  persistThemeColors();
  applyTheme();
  return true;
}

export function setThemePalette(
  overrides: ThemeColorOverrides,
  theme: ThemeId = themeState.current,
): boolean {
  const cleaned: ThemeColorOverrides = {};
  for (const slot of THEME_COLOR_SLOTS) {
    const raw = overrides[slot];
    if (raw === undefined) continue;
    const normalized = parseHexColor(raw);
    if (!normalized) return false;
    if (normalized !== THEME_DEFAULT_COLORS[theme][slot]) {
      cleaned[slot] = normalized;
    }
  }
  const next: ThemeColorsByTheme = { ...themeState.colors };
  if (Object.keys(cleaned).length === 0) delete next[theme];
  else next[theme] = cleaned;
  themeState.colors = next;
  persistThemeColors();
  applyTheme();
  return true;
}

export function resetThemeColor(slot: ThemeColorSlot, theme: ThemeId = themeState.current): void {
  const existing = themeState.colors[theme];
  if (!existing || !(slot in existing)) return;
  const current = { ...existing };
  delete current[slot];
  const next: ThemeColorsByTheme = { ...themeState.colors };
  if (Object.keys(current).length === 0) delete next[theme];
  else next[theme] = current;
  themeState.colors = next;
  persistThemeColors();
  applyTheme();
}

export function resetThemeColors(theme: ThemeId = themeState.current): void {
  if (!themeState.colors[theme]) return;
  const next: ThemeColorsByTheme = { ...themeState.colors };
  delete next[theme];
  themeState.colors = next;
  persistThemeColors();
  applyTheme();
}

export function setPrismOption<K extends keyof PrismThemeOptions>(
  key: K,
  value: PrismThemeOptions[K],
): void {
  themeState.prism[key] = value;
  writeStorage(PRISM_OPTIONS_STORAGE_KEY, JSON.stringify(themeState.prism));
}

const listeners = new Set<(theme: ThemeId) => void>();

function notifyListeners(theme: ThemeId): void {
  for (const listener of listeners) listener(theme);
}

export function subscribeTheme(listener: (theme: ThemeId) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function applyTheme(root?: HTMLElement | null): void {
  const target = root ?? (typeof document === "undefined" ? null : document.documentElement);
  if (!target) return;
  target.dataset.theme = themeState.current;
  if (!target.style) return;
  const derived = deriveThemeVariables(themeState.current, themeColorOverrides(themeState.current));
  for (const prop of MANAGED_THEME_CSS_VARS) {
    const value = derived[prop];
    if (value !== undefined) target.style.setProperty(prop, value);
    else target.style.removeProperty(prop);
  }
}

export function setTheme(value: unknown, options: { persist?: boolean } = {}): boolean {
  const parsed = ThemeIdSchema.safeParse(value);
  if (!parsed.success) return false;
  const changed = themeState.current !== parsed.data;
  themeState.current = parsed.data;
  applyTheme();
  if (options.persist !== false) {
    writeStorage(THEME_STORAGE_KEY, parsed.data);
  }
  if (changed) notifyListeners(parsed.data);
  return true;
}

export function initializeTheme(root?: HTMLElement | null): () => void {
  themeState.current = parseTheme(readStorage(THEME_STORAGE_KEY));
  themeState.prism = parsePrismOptions(readStorage(PRISM_OPTIONS_STORAGE_KEY));
  themeState.colors = parseThemeColors(readStorage(THEME_COLORS_STORAGE_KEY));
  applyTheme(root);

  const sync = (event: StorageEvent): void => {
    if (event.key === null || event.key === PRISM_OPTIONS_STORAGE_KEY) {
      themeState.prism = parsePrismOptions(event.key === null ? null : event.newValue);
    }
    if (event.key === null || event.key === THEME_COLORS_STORAGE_KEY) {
      themeState.colors = parseThemeColors(event.key === null ? null : event.newValue);
      applyTheme(root);
    }
    if (event.key !== null && event.key !== THEME_STORAGE_KEY) return;
    const next = parseTheme(event.key === null ? null : event.newValue);
    if (next === themeState.current) return;
    themeState.current = next;
    applyTheme(root);
    notifyListeners(next);
  };
  window.addEventListener("storage", sync);
  return () => window.removeEventListener("storage", sync);
}

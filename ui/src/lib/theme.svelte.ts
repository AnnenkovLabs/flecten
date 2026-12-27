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
import { deriveThemeVariables, MANAGED_THEME_CSS_VARS, parseHexColor } from "./themes/color-math";
import { changeTheme } from "./themes/transition";

export const THEME_STORAGE_KEY = "flecten.theme";
export const PRISM_OPTIONS_STORAGE_KEY = "flecten.theme.prism";
export const THEME_COLORS_STORAGE_KEY = "flecten.theme.colors";
export const SIMPLE_LOOK_STORAGE_KEY = "flecten.theme.simple";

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
  /** The simplified interface: the same theme without frames and dividers. */
  simple: boolean;
  prism: PrismThemeOptions;
  colors: ThemeColorsByTheme;
}>({
  current: parseTheme(readStorage(THEME_STORAGE_KEY)),
  simple: readStorage(SIMPLE_LOOK_STORAGE_KEY) === "true",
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

function writeThemeColors(theme: ThemeId, overrides: ThemeColorOverrides): void {
  const next: ThemeColorsByTheme = { ...themeState.colors };
  if (Object.keys(overrides).length === 0) delete next[theme];
  else next[theme] = overrides;
  themeState.colors = next;
  persistThemeColors();
  applyTheme();
  notifyListeners(themeState.current);
}

/** A drag in the colour picker: live and direct, without a transition. */
export function setThemeColor(
  slot: ThemeColorSlot,
  value: string,
  theme: ThemeId = themeState.current,
): boolean {
  const normalized = parseHexColor(value);
  if (!normalized) return false;
  changeTheme(() => {
    const current = { ...(themeState.colors[theme] ?? {}) };
    if (normalized === THEME_DEFAULT_COLORS[theme][slot]) delete current[slot];
    else current[slot] = normalized;
    writeThemeColors(theme, current);
  });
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
  changeTheme(() => writeThemeColors(theme, cleaned), {});
  return true;
}

export function resetThemeColor(slot: ThemeColorSlot, theme: ThemeId = themeState.current): void {
  if (themeState.colors[theme]?.[slot] === undefined) return;
  changeTheme(() => {
    const current = { ...(themeState.colors[theme] ?? {}) };
    delete current[slot];
    writeThemeColors(theme, current);
  }, {});
}

export function resetThemeColors(theme: ThemeId = themeState.current): void {
  if (!themeState.colors[theme]) return;
  changeTheme(() => writeThemeColors(theme, {}), {});
}

export function setPrismOption<K extends keyof PrismThemeOptions>(
  key: K,
  value: PrismThemeOptions[K],
): void {
  themeState.prism[key] = value;
  writeStorage(PRISM_OPTIONS_STORAGE_KEY, JSON.stringify(themeState.prism));
}

export function setSimpleLook(simple: boolean): void {
  if (themeState.simple === simple) return;
  writeStorage(SIMPLE_LOOK_STORAGE_KEY, String(simple));
  changeTheme(() => {
    themeState.simple = simple;
    applyTheme();
  }, {});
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
  if (themeState.simple) target.dataset.look = "simple";
  else delete target.dataset.look;
  if (!target.style) return;
  const derived = deriveThemeVariables(themeState.current, themeColorOverrides(themeState.current));
  for (const prop of MANAGED_THEME_CSS_VARS) {
    const value = derived[prop];
    if (value !== undefined) target.style.setProperty(prop, value);
    else target.style.removeProperty(prop);
  }
}

/** The theme asked for while its picture is still being taken. */
let wanted: ThemeId | null = null;

function showTheme(theme: ThemeId, root?: HTMLElement | null): void {
  const changed = themeState.current !== theme;
  themeState.current = theme;
  if (wanted === theme) wanted = null;
  applyTheme(root);
  if (changed) notifyListeners(theme);
}

/** `from` is what the person acted on: the new theme arrives from there. */
export function setTheme(
  value: unknown,
  options: { persist?: boolean; from?: Element | undefined } = {},
): boolean {
  const parsed = ThemeIdSchema.safeParse(value);
  if (!parsed.success) return false;
  const changed = (wanted ?? themeState.current) !== parsed.data;
  wanted = parsed.data;
  if (options.persist !== false) {
    writeStorage(THEME_STORAGE_KEY, parsed.data);
  }
  changeTheme(
    () => showTheme(parsed.data),
    changed ? { arrive: parsed.data, from: options.from } : undefined,
  );
  return true;
}

export function initializeTheme(root?: HTMLElement | null): () => void {
  themeState.current = parseTheme(readStorage(THEME_STORAGE_KEY));
  themeState.simple = readStorage(SIMPLE_LOOK_STORAGE_KEY) === "true";
  themeState.prism = parsePrismOptions(readStorage(PRISM_OPTIONS_STORAGE_KEY));
  themeState.colors = parseThemeColors(readStorage(THEME_COLORS_STORAGE_KEY));
  applyTheme(root);

  const sync = (event: StorageEvent): void => {
    if (event.key === null || event.key === PRISM_OPTIONS_STORAGE_KEY) {
      themeState.prism = parsePrismOptions(event.key === null ? null : event.newValue);
    }
    if (event.key === null || event.key === SIMPLE_LOOK_STORAGE_KEY) {
      changeTheme(() => {
        themeState.simple = event.key !== null && event.newValue === "true";
        applyTheme(root);
      });
    }
    if (event.key === null || event.key === THEME_COLORS_STORAGE_KEY) {
      const colors = parseThemeColors(event.key === null ? null : event.newValue);
      changeTheme(() => {
        themeState.colors = colors;
        applyTheme(root);
      });
    }
    if (event.key !== null && event.key !== THEME_STORAGE_KEY) return;
    const next = parseTheme(event.key === null ? null : event.newValue);
    if (next === (wanted ?? themeState.current)) return;
    wanted = next;
    changeTheme(() => showTheme(next, root), { arrive: next });
  };
  window.addEventListener("storage", sync);
  return () => window.removeEventListener("storage", sync);
}

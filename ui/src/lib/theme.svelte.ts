import { DEFAULT_THEME, type ThemeId, ThemeIdSchema } from "../../../shared/theme";

export const THEME_STORAGE_KEY = "flecten.theme";
export const PRISM_OPTIONS_STORAGE_KEY = "flecten.theme.prism";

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

export const themeState = $state<{
  current: ThemeId;
  prism: PrismThemeOptions;
}>({
  current: parseTheme(readStorage(THEME_STORAGE_KEY)),
  prism: parsePrismOptions(readStorage(PRISM_OPTIONS_STORAGE_KEY)),
});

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
  applyTheme(root);

  const sync = (event: StorageEvent): void => {
    if (event.key === null || event.key === PRISM_OPTIONS_STORAGE_KEY) {
      themeState.prism = parsePrismOptions(event.key === null ? null : event.newValue);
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

import { getDesktop } from "./desktop";
import type { Catalog, MessageKey } from "./i18n/catalogs";
import { english, loadLocaleCatalog } from "./i18n/load-locale";
import { isLocale, LOCALE_STORAGE_KEY, type Locale, savedLocale } from "./i18n/locales";
import { syncTelemetryLocale, trackUiAction } from "./telemetry";

export const i18n = $state({ locale: savedLocale() });
const loaded = $state<Partial<Record<Locale, Catalog>>>({ en: english });
const pending = new Map<Locale, Promise<void>>();

/** Pre-registers catalogs synchronously (used by unit test preload). */
export function registerCatalogs(map: Partial<Record<Locale, Catalog>>): void {
  Object.assign(loaded, map);
}

/** Loads the message catalog for a locale if it is not already in memory. */
export function ensureLocale(locale: Locale): Promise<void> {
  if (loaded[locale]) return Promise.resolve();
  const inflight = pending.get(locale);
  if (inflight) return inflight;
  const task = loadLocaleCatalog(locale)
    .then((catalog) => {
      loaded[locale] = catalog;
    })
    .finally(() => {
      pending.delete(locale);
    });
  pending.set(locale, task);
  return task;
}

/** UI language belongs to this app profile, independently of agent and voice settings. */
export function setLocale(value: unknown): void {
  if (!isLocale(value)) return;
  i18n.locale = value;
  void ensureLocale(value);
  if (typeof document !== "undefined") document.documentElement.lang = value;
  if (typeof window !== "undefined") getDesktop()?.setLocale?.(value);
  syncTelemetryLocale(value);
  trackUiAction("locale_changed", value);
  try {
    globalThis.localStorage?.setItem(LOCALE_STORAGE_KEY, value);
  } catch {
    // A blocked storage backend must not prevent changing the language in this window.
  }
}

export function t(key: MessageKey, values: readonly unknown[] = []): string {
  const message = loaded[i18n.locale]?.[key] ?? english[key];
  if (typeof message === "string") return message;
  return message
    .map((part) => (typeof part === "number" ? String(values[part] ?? "") : part))
    .join("");
}

export function initializeLocale(): () => void {
  if (typeof window === "undefined") return () => {};
  void ensureLocale(i18n.locale);
  document.documentElement.lang = i18n.locale;
  getDesktop()?.setLocale?.(i18n.locale);
  syncTelemetryLocale(i18n.locale);
  const sync = (event: StorageEvent): void => {
    if (event.key === LOCALE_STORAGE_KEY) {
      i18n.locale = isLocale(event.newValue) ? event.newValue : "en";
      void ensureLocale(i18n.locale);
      document.documentElement.lang = i18n.locale;
      getDesktop()?.setLocale?.(i18n.locale);
      syncTelemetryLocale(i18n.locale);
    }
  };
  window.addEventListener("storage", sync);
  return () => window.removeEventListener("storage", sync);
}

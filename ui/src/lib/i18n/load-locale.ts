import type { Catalog } from "./catalogs";
import type { Locale } from "./locales";
import english from "./messages/en/index";

export { english };

const LOADERS: Record<Exclude<Locale, "en">, () => Promise<{ default: Catalog }>> = {
  "zh-Hans": () => import("./messages/zh-Hans/index"),
  "pt-BR": () => import("./messages/pt-BR/index"),
  es: () => import("./messages/es/index"),
  ja: () => import("./messages/ja/index"),
  uk: () => import("./messages/uk/index"),
  ru: () => import("./messages/ru/index"),
};

/** Loads one non-English message catalog chunk on demand so startup parses only the active language. */
export async function loadLocaleCatalog(locale: Locale): Promise<Catalog> {
  if (locale === "en") return english;
  return (await LOADERS[locale]()).default;
}

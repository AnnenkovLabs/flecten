import { THEME_IDS, ThemeIdSchema } from "../../../../shared/theme";
import { isLocale, locales } from "../i18n/locales";
import { i18n, setLocale } from "../i18n.svelte";
import { INTERFACE_SCALE, interfaceScale, setInterfaceScale } from "../interface-scale.svelte";
import { setTheme, themeState } from "../theme.svelte";

export function appearanceState(): Record<string, unknown> {
  return {
    theme: themeState.current,
    availableThemes: [...THEME_IDS],
    language: i18n.locale,
    availableLanguages: locales.map((locale) => locale.id),
    interfaceScalePercent: interfaceScale.percent,
    availableScales: `${INTERFACE_SCALE.min} to ${INTERFACE_SCALE.max} in steps of ${INTERFACE_SCALE.step}`,
  };
}

/** Everything asked for is checked before anything changes. */
export function changeAppearance(change: {
  theme?: string | undefined;
  language?: string | undefined;
  scale?: number | undefined;
}): Record<string, unknown> {
  const { theme, language, scale } = change;
  if (theme !== undefined && !ThemeIdSchema.safeParse(theme).success)
    throw new Error(`There is no theme "${theme}". Themes: ${THEME_IDS.join(", ")}.`);
  if (language !== undefined && !isLocale(language))
    throw new Error(
      `There is no language "${language}". Languages: ${locales.map((l) => l.id).join(", ")}.`,
    );
  const { min, max, step } = INTERFACE_SCALE;
  if (scale !== undefined && !(scale >= min && scale <= max && scale % step === 0))
    throw new Error(`The interface scale goes from ${min} to ${max} in steps of ${step}.`);
  if (theme !== undefined) setTheme(theme);
  if (language !== undefined) setLocale(language);
  if (scale !== undefined) setInterfaceScale(scale);
  // A theme switches behind its transition, so the answer names the one that was asked for.
  return { ...appearanceState(), ...(theme === undefined ? {} : { theme }) };
}

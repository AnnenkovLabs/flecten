import type { editor } from "monaco-editor";
import type { ThemeColorSlot } from "../../../../shared/theme";
import { mixHex, readableSecondary, relativeLuminance } from "../themes/color-math";

/** The colors the stock editor themes write text and accents in, each with its own alpha. */
const TEXT = ["#f0efed", "#e8e6e2", "#f5f5f5", "#e8ebf2"];
const ACCENT = ["#b7a1e8", "#669df6"];

/** A stock editor theme on the palette of the person: syntax keeps its hues and stays readable. */
export function paletteTheme(
  stock: editor.IStandaloneThemeData,
  { bg, surface, text, primary }: Record<ThemeColorSlot, string>,
): editor.IStandaloneThemeData {
  const light = relativeLuminance(bg) > 0.45;
  const chosen = mixHex(surface, text, 0.88);
  const paint = (value: string): string => {
    const hue = value.slice(0, 7);
    const alpha = value.slice(7);
    if (TEXT.includes(hue)) return text + alpha;
    if (ACCENT.includes(hue)) return primary + alpha;
    return alpha ? value : readableSecondary(value, [bg]);
  };
  const colors = Object.fromEntries(
    Object.entries(stock.colors).map(([name, value]) => [name, paint(value)]),
  );
  return {
    base: light ? "vs" : "vs-dark",
    inherit: true,
    rules: stock.rules.map((rule) => ({
      ...rule,
      ...(rule.foreground ? { foreground: paint(`#${rule.foreground}`).slice(1) } : {}),
      ...(rule.background ? { background: bg.slice(1) } : {}),
    })),
    colors: {
      ...colors,
      "editor.background": bg,
      "editorCursor.background": bg,
      "editorGutter.background": bg,
      "editorStickyScroll.background": bg,
      "minimap.background": bg,
      "input.background": bg,
      "editor.lineHighlightBackground": mixHex(bg, text, 0.96),
      "editorStickyScrollHover.background": mixHex(bg, text, 0.96),
      "editorWidget.background": surface,
      "menu.background": surface,
      "menu.selectionBackground": chosen,
      "list.hoverBackground": chosen,
    },
  };
}

import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker.js?worker";
import { THEME_COLOR_SLOTS, type ThemeColorSlot, type ThemeId } from "../../../../shared/theme";
import { getDesktop } from "../desktop";
import { hasCustomThemeColors, subscribeTheme, themeColorValue, themeState } from "../theme.svelte";
import { paletteTheme } from "./editor-palette";
import {
  FLECTEN_FLEXURE_THEME,
  FLECTEN_MINIMALISM_THEME,
  FLECTEN_OBSIDIAN_PRISM_THEME,
  FLECTEN_THEME,
  flectenDarkTheme,
  flectenFlexureTheme,
  flectenMinimalismTheme,
  flectenObsidianPrismTheme,
  monacoThemeFor,
} from "./editor-theme";

let initialized = false;

const STOCK = {
  [FLECTEN_THEME]: flectenDarkTheme,
  [FLECTEN_MINIMALISM_THEME]: flectenMinimalismTheme,
  [FLECTEN_OBSIDIAN_PRISM_THEME]: flectenObsidianPrismTheme,
  [FLECTEN_FLEXURE_THEME]: flectenFlexureTheme,
};

function showTheme(theme: ThemeId): void {
  const name = monacoThemeFor(theme);
  const colors = Object.fromEntries(
    THEME_COLOR_SLOTS.map((slot) => [slot, themeColorValue(slot, theme)]),
  ) as Record<ThemeColorSlot, string>;
  monaco.editor.defineTheme(
    name,
    hasCustomThemeColors(theme) ? paletteTheme(STOCK[name], colors) : STOCK[name],
  );
  monaco.editor.setTheme(name);
}

const QUIET_MODE = {
  completionItems: false,
  hovers: false,
  documentSymbols: false,
  definitions: false,
  references: false,
  documentHighlights: false,
  rename: false,
  diagnostics: false,
  documentRangeFormattingEdits: false,
  signatureHelp: false,
  onTypeFormattingEdits: false,
  codeActions: false,
  inlayHints: false,
  colors: false,
  foldingRanges: false,
  selectionRanges: false,
  documentFormattingEdits: false,
};

/**
 * Configure Monaco once in the renderer:
 * - Use the lightweight core editor worker (no heavy TS/CSS/HTML LSP workers)
 * - Keep JSON tokenization active while disabling noisy diagnostic squiggles/popups
 * - Show the theme and the palette of the person
 */
export function initMonaco(): typeof monaco {
  if (initialized) return monaco;
  initialized = true;

  globalThis.MonacoEnvironment = {
    getWorker() {
      return new EditorWorker();
    },
  };

  monaco.typescript.typescriptDefaults.setDiagnosticsOptions({
    noSemanticValidation: true,
    noSyntaxValidation: true,
    noSuggestionDiagnostics: true,
  });
  monaco.typescript.javascriptDefaults.setDiagnosticsOptions({
    noSemanticValidation: true,
    noSyntaxValidation: true,
    noSuggestionDiagnostics: true,
  });
  monaco.typescript.typescriptDefaults.setModeConfiguration(QUIET_MODE);
  monaco.typescript.javascriptDefaults.setModeConfiguration(QUIET_MODE);
  monaco.css.cssDefaults.setOptions({ validate: false });
  monaco.css.scssDefaults.setOptions({ validate: false });
  monaco.css.lessDefaults.setOptions({ validate: false });
  monaco.css.cssDefaults.setModeConfiguration(QUIET_MODE);
  monaco.css.scssDefaults.setModeConfiguration(QUIET_MODE);
  monaco.css.lessDefaults.setModeConfiguration(QUIET_MODE);
  monaco.html.htmlDefaults.setModeConfiguration(QUIET_MODE);
  monaco.json.jsonDefaults.setDiagnosticsOptions({ validate: false });
  monaco.json.jsonDefaults.setModeConfiguration({
    ...QUIET_MODE,
    tokens: true,
  });

  // Monaco opens a link with `window.open`, which the app refuses.
  monaco.editor.registerLinkOpener({
    open: (uri) => {
      if (uri.scheme !== "http" && uri.scheme !== "https") return false;
      void getDesktop()?.openExternal?.(uri.toString(true));
      return true;
    },
  });
  showTheme(themeState.current);
  subscribeTheme(showTheme);
  return monaco;
}

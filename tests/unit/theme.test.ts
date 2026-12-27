import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  DEFAULT_THEME,
  THEME_COLOR_PRESETS,
  THEME_DEFAULT_COLORS,
  THEME_IDS,
} from "../../shared/theme";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { paletteTheme } from "../../ui/src/lib/ide/editor-palette";
import {
  FLECTEN_FLEXURE_THEME,
  FLECTEN_MINIMALISM_THEME,
  FLECTEN_OBSIDIAN_PRISM_THEME,
  FLECTEN_THEME,
  flectenDarkTheme,
  monacoThemeFor,
} from "../../ui/src/lib/ide/editor-theme";
import { searchSettingsSections } from "../../ui/src/lib/settings/sections";
import {
  applyTheme,
  hasCustomThemeColors,
  initializeTheme,
  PRISM_OPTIONS_STORAGE_KEY,
  parseTheme,
  resetThemeColor,
  resetThemeColors,
  SIMPLE_LOOK_STORAGE_KEY,
  setPrismOption,
  setSimpleLook,
  setTheme,
  setThemeColor,
  setThemePalette,
  subscribeTheme,
  THEME_COLORS_STORAGE_KEY,
  THEME_STORAGE_KEY,
  themeColorValue,
  themeState,
} from "../../ui/src/lib/theme.svelte";
import {
  contrastRatio,
  deriveThemeVariables,
  formatColor,
  hexToRgb,
  hsvToRgb,
  parseColorInput,
  parseHexColor,
  pickOnColor,
  rgbToHex,
  rgbToHsv,
} from "../../ui/src/lib/themes/color-math";
import { createDefaultMascots, stepMascots } from "../../ui/src/lib/themes/prism-mascots";

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.get(key) ?? null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, String(value));
    },
  };
}

function createFakeRoot(): HTMLElement {
  return { dataset: {} } as unknown as HTMLElement;
}

function createStyledRoot(): { root: HTMLElement; props: Map<string, string> } {
  const props = new Map<string, string>();
  const root = {
    dataset: {},
    style: {
      setProperty(name: string, value: string) {
        props.set(name, value);
      },
      removeProperty(name: string) {
        props.delete(name);
      },
    },
  } as unknown as HTMLElement;
  return { root, props };
}

describe("themes", () => {
  const originalStorage = globalThis.localStorage;
  const originalWindow = globalThis.window;

  beforeEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: createMemoryStorage(),
      configurable: true,
      writable: true,
    });
    const listeners = new Set<EventListener>();
    Object.defineProperty(globalThis, "window", {
      value: {
        addEventListener(_type: string, listener: EventListener) {
          listeners.add(listener);
        },
        removeEventListener(_type: string, listener: EventListener) {
          listeners.delete(listener);
        },
      },
      configurable: true,
      writable: true,
    });
    resetThemeColors("default");
    resetThemeColors("minimalism");
    resetThemeColors("obsidian-prism");
    setTheme(DEFAULT_THEME);
  });

  afterEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: originalStorage,
      configurable: true,
      writable: true,
    });
    Object.defineProperty(globalThis, "window", {
      value: originalWindow,
      configurable: true,
      writable: true,
    });
    setLocale("en");
  });

  test("validates, applies, persists, and notifies subscribers on theme switches", () => {
    expect(THEME_IDS).toEqual(["default", "minimalism", "obsidian-prism", "flexure"]);
    expect(parseTheme("unknown")).toBe("default");
    expect(parseTheme("minimalism")).toBe("minimalism");
    expect(parseTheme("obsidian-prism")).toBe("obsidian-prism");

    const root = createFakeRoot();
    const seen: string[] = [];
    const unsubscribe = subscribeTheme((next) => seen.push(next));

    try {
      applyTheme(root);
      expect(root.dataset.theme).toBe("default");

      expect(setTheme("minimalism")).toBe(true);
      applyTheme(root);
      expect(themeState.current).toBe("minimalism");
      expect(root.dataset.theme).toBe("minimalism");
      expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("minimalism");

      // Preview-only updates change active state without overwriting stored choice.
      expect(setTheme("obsidian-prism", { persist: false })).toBe(true);
      expect(themeState.current).toBe("obsidian-prism");
      expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("minimalism");

      // Reject invalid values without mutating state.
      expect(setTheme("cyberpunk")).toBe(false);
      expect(setTheme(42)).toBe(false);
      expect(themeState.current).toBe("obsidian-prism");

      expect(seen).toEqual(["minimalism", "obsidian-prism"]);
    } finally {
      unsubscribe();
    }
  });

  test("restores persisted theme on initialization and falls back cleanly on corruption", () => {
    const root = createFakeRoot();
    localStorage.setItem(THEME_STORAGE_KEY, "obsidian-prism");
    const release = initializeTheme(root);
    try {
      expect(themeState.current).toBe("obsidian-prism");
      expect(root.dataset.theme).toBe("obsidian-prism");
    } finally {
      release();
    }

    localStorage.setItem(THEME_STORAGE_KEY, "invalid-theme");
    const releaseFallback = initializeTheme(root);
    try {
      expect(themeState.current).toBe("default");
      expect(root.dataset.theme).toBe("default");
    } finally {
      releaseFallback();
    }
  });

  test("the editor follows the palette, and its syntax stays readable on it", () => {
    const preset = THEME_COLOR_PRESETS.find(({ id }) => id === "daylight");
    const daylight = { ...THEME_DEFAULT_COLORS.default, ...preset?.colors };
    const theme = paletteTheme(flectenDarkTheme, daylight);
    expect(theme.base).toBe("vs");
    expect(theme.colors["editorGutter.background"]).toBe(daylight.bg);
    expect(theme.colors["editor.selectionBackground"]).toBe(`${daylight.primary}34`);
    for (const { foreground } of theme.rules)
      if (foreground)
        expect(contrastRatio(`#${foreground}`, daylight.bg)).toBeGreaterThanOrEqual(4.5);
  });

  test("maps Monaco themes and exposes searchable Themes settings section", () => {
    expect(monacoThemeFor("default")).toBe(FLECTEN_THEME);
    expect(monacoThemeFor("minimalism")).toBe(FLECTEN_MINIMALISM_THEME);
    expect(monacoThemeFor("obsidian-prism")).toBe(FLECTEN_OBSIDIAN_PRISM_THEME);
    expect(monacoThemeFor("flexure")).toBe(FLECTEN_FLEXURE_THEME);

    setLocale("en");
    expect(searchSettingsSections("Themes").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Cursor").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Obsidian Prism").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Accent").map((s) => s.id)).toEqual(["themes"]);

    setLocale("ru");
    expect(searchSettingsSections("Темы").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Цвета").map((s) => s.id)).toEqual(["themes"]);
  });

  test("the simplified look is kept, survives a theme change, and leaves no mark when off", () => {
    const root = { dataset: {} as Record<string, string> } as unknown as HTMLElement;
    setSimpleLook(true);
    setTheme("obsidian-prism");
    applyTheme(root);
    expect(root.dataset).toEqual({ theme: "obsidian-prism", look: "simple" });

    themeState.simple = false;
    initializeTheme(root)();
    expect(themeState.simple).toBe(true);

    setSimpleLook(false);
    applyTheme(root);
    expect(localStorage.getItem(SIMPLE_LOOK_STORAGE_KEY)).toBe("false");
    expect("look" in root.dataset).toBe(false);
  });

  test("persists Obsidian Prism companion/shader options and advances mascot moods", () => {
    setPrismOption("companions", false);
    setPrismOption("shaders", false);
    expect(themeState.prism).toEqual({ companions: false, shaders: false });
    expect(JSON.parse(localStorage.getItem(PRISM_OPTIONS_STORAGE_KEY) ?? "{}")).toEqual({
      companions: false,
      shaders: false,
    });

    const release = initializeTheme(createFakeRoot());
    try {
      expect(themeState.prism).toEqual({ companions: false, shaders: false });
    } finally {
      release();
    }

    const mascots = createDefaultMascots();
    stepMascots(mascots, { running: true, idleSeconds: 0, tick: 1 });
    expect(mascots[0].mood).toBe("working");
    expect(mascots[1].mood).toBe("working");

    stepMascots(mascots, { running: false, idleSeconds: 30, tick: 2 });
    expect(mascots[0].mood).toBe("sleep");
    expect(mascots[1].mood).toBe("sleep");
  });

  test("parses color formats, computes contrast, and derives theme CSS variables", () => {
    expect(parseHexColor("#38f")).toBe("#3388ff");
    expect(parseHexColor("B7A1E8")).toBe("#b7a1e8");
    expect(parseHexColor("not-a-color")).toBeNull();

    expect(parseColorInput("#52c48c")).toBe("#52c48c");
    expect(parseColorInput("rgb(82, 196, 140)")).toBe("#52c48c");
    expect(parseColorInput("hsl(151, 49%, 55%)")).toMatch(/^#[0-9a-f]{6}$/);
    expect(parseColorInput("hsl(bad)")).toBeNull();

    expect(formatColor("#52c48c", "hex")).toBe("#52C48C");
    expect(formatColor("#52c48c", "rgb")).toBe("rgb(82, 196, 140)");
    expect(formatColor("#52c48c", "hsl")).toStartWith("hsl(");

    const roundTrip = rgbToHex(hsvToRgb(rgbToHsv(hexToRgb("#669df6"))));
    expect(roundTrip).toBe("#669df6");

    expect(contrastRatio("#ffffff", "#000000")).toBeCloseTo(21, 1);
    expect(pickOnColor("#f7f7f5")).toBe("#111116");
    expect(pickOnColor("#0e0f14")).toBe("#f7f7f8");

    expect(deriveThemeVariables("default", {})).toEqual({});
    const accentOnly = deriveThemeVariables("default", { primary: "#52c48c" });
    expect(accentOnly["--primary"]).toBe("#52c48c");
    expect(accentOnly["--on-primary"]).toBe("#111116");
    expect(accentOnly["--bg"]).toBeUndefined();

    const daylight = deriveThemeVariables("default", {
      primary: "#6355d9",
      bg: "#f7f7f5",
      surface: "#ffffff",
      sidebar: "#efeeeb",
      text: "#18181b",
    });
    expect(daylight["color-scheme"]).toBe("light");
    expect(daylight["--bg"]).toBe("#f7f7f5");
    expect(daylight["--custom-shell-frame"]).toBe("#efeeeb");
    for (const ink of ["--text-2", "--muted"]) {
      for (const background of ["--bg", "--surface", "--raised", "--raised-hover", "--sidebar"]) {
        expect(
          contrastRatio(daylight[ink] ?? "#ffffff", daylight[background] ?? "#ffffff"),
        ).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  test("the Dark palette sets its own shades in every theme, and a changed color mixes them again", () => {
    const dark = THEME_COLOR_PRESETS.find((preset) => preset.id === "dark")!.colors;
    for (const theme of THEME_IDS) {
      const vars = deriveThemeVariables(theme, dark);
      expect(vars).toMatchObject({
        "--bg": "#000000",
        "--raised": "#1a1a1a",
        "--on-primary": "#ffffff",
        "--add": "#00d492",
      });
      const mixed = deriveThemeVariables(theme, { ...dark, surface: "#222222" });
      expect(mixed["--raised"]).not.toBe("#1a1a1a");
      expect(mixed["--add"]).toBeUndefined();
    }
  });

  test("persists custom theme colors per theme and applies or clears CSS properties", () => {
    const { root, props } = createStyledRoot();
    applyTheme(root);
    expect(props.size).toBe(0);
    expect(hasCustomThemeColors()).toBe(false);

    expect(setThemeColor("primary", "invalid")).toBe(false);
    expect(setThemeColor("primary", "#52c48c")).toBe(true);
    expect(hasCustomThemeColors("default")).toBe(true);
    expect(themeColorValue("primary", "default")).toBe("#52c48c");
    applyTheme(root);
    expect(props.get("--primary")).toBe("#52c48c");

    // Switching themes keeps per-theme palettes isolated.
    setTheme("obsidian-prism");
    applyTheme(root);
    expect(hasCustomThemeColors("obsidian-prism")).toBe(false);
    expect(props.size).toBe(0);

    setThemePalette({ primary: "#e8b366", bg: "#171512" }, "obsidian-prism");
    applyTheme(root);
    expect(props.get("--primary")).toBe("#e8b366");
    expect(props.get("--bg")).toBe("#171512");

    // Reload restores saved overrides and drops malformed entries.
    const stored = JSON.parse(localStorage.getItem(THEME_COLORS_STORAGE_KEY) ?? "{}") as Record<
      string,
      unknown
    >;
    stored.invalid = { primary: "#ffffff" };
    localStorage.setItem(THEME_COLORS_STORAGE_KEY, JSON.stringify(stored));
    const release = initializeTheme(root);
    try {
      expect(themeColorValue("primary", "default")).toBe("#52c48c");
      expect(themeColorValue("primary", "obsidian-prism")).toBe("#e8b366");
    } finally {
      release();
    }

    resetThemeColor("bg", "obsidian-prism");
    expect(themeColorValue("bg", "obsidian-prism")).toBe(THEME_DEFAULT_COLORS["obsidian-prism"].bg);
    resetThemeColors("obsidian-prism");
    applyTheme(root);
    expect(hasCustomThemeColors("obsidian-prism")).toBe(false);
    expect(props.size).toBe(0);
  });
});

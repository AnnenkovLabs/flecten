import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { DEFAULT_THEME, THEME_IDS } from "../../shared/theme";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import {
  FLECTEN_MINIMALISM_THEME,
  FLECTEN_OBSIDIAN_PRISM_THEME,
  FLECTEN_THEME,
  monacoThemeFor,
} from "../../ui/src/lib/ide/editor-theme";
import { searchSettingsSections } from "../../ui/src/lib/settings/sections";
import {
  applyTheme,
  initializeTheme,
  PRISM_OPTIONS_STORAGE_KEY,
  parseTheme,
  setPrismOption,
  setTheme,
  subscribeTheme,
  THEME_STORAGE_KEY,
  themeState,
} from "../../ui/src/lib/theme.svelte";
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
    expect(THEME_IDS).toEqual(["default", "minimalism", "obsidian-prism"]);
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

  test("maps Monaco themes and exposes searchable Themes settings section", () => {
    expect(monacoThemeFor("default")).toBe(FLECTEN_THEME);
    expect(monacoThemeFor("minimalism")).toBe(FLECTEN_MINIMALISM_THEME);
    expect(monacoThemeFor("obsidian-prism")).toBe(FLECTEN_OBSIDIAN_PRISM_THEME);

    setLocale("en");
    expect(searchSettingsSections("Themes").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Cursor").map((s) => s.id)).toEqual(["themes"]);
    expect(searchSettingsSections("Obsidian Prism").map((s) => s.id)).toEqual(["themes"]);

    setLocale("ru");
    expect(searchSettingsSections("Темы").map((s) => s.id)).toEqual(["themes"]);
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
});

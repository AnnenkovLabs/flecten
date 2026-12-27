import { z } from "zod";

export const THEME_IDS = ["default", "minimalism", "obsidian-prism", "flexure"] as const;
export type ThemeId = (typeof THEME_IDS)[number];

export const DEFAULT_THEME: ThemeId = "default";

export const ThemeIdSchema = z.enum(THEME_IDS);

export const THEME_COLOR_SLOTS = ["primary", "bg", "surface", "sidebar", "text"] as const;
export type ThemeColorSlot = (typeof THEME_COLOR_SLOTS)[number];

export type ThemeColorOverrides = Partial<Record<ThemeColorSlot, string>>;
export type ThemeColorsByTheme = Partial<Record<ThemeId, ThemeColorOverrides>>;

export const THEME_DEFAULT_COLORS: Record<ThemeId, Record<ThemeColorSlot, string>> = {
  default: {
    primary: "#b7a1e8",
    bg: "#171717",
    surface: "#1b1b1b",
    sidebar: "#0e0e0e",
    text: "#f0efed",
  },
  minimalism: {
    primary: "#f0f0f0",
    bg: "#181818",
    surface: "#1f1f1f",
    sidebar: "#141414",
    text: "#f0f0f0",
  },
  "obsidian-prism": {
    primary: "#669df6",
    bg: "#0e0f14",
    surface: "#13151d",
    sidebar: "#08090d",
    text: "#f2f3f7",
  },
  flexure: {
    primary: "#b7a1e8",
    bg: "#121217",
    surface: "#1a1a20",
    sidebar: "#060608",
    text: "#f1eff4",
  },
};

export interface ThemeColorPreset {
  id: string;
  colors: ThemeColorOverrides;
  preview: readonly [string, string, string];
}

export const THEME_COLOR_PRESETS: readonly ThemeColorPreset[] = [
  {
    id: "iris",
    colors: {
      primary: "#b7a1e8",
      bg: "#171717",
      surface: "#1b1b1b",
      sidebar: "#0e0e0e",
      text: "#f0efed",
    },
    preview: ["#171717", "#1b1b1b", "#b7a1e8"],
  },
  {
    id: "cobalt",
    colors: {
      primary: "#669df6",
      bg: "#0e0f14",
      surface: "#13151d",
      sidebar: "#08090d",
      text: "#f2f3f7",
    },
    preview: ["#0e0f14", "#13151d", "#669df6"],
  },
  {
    id: "emerald",
    colors: {
      primary: "#52c48c",
      bg: "#111614",
      surface: "#171d1a",
      sidebar: "#0b0f0d",
      text: "#eef3f0",
    },
    preview: ["#111614", "#171d1a", "#52c48c"],
  },
  {
    id: "amber",
    colors: {
      primary: "#e8b366",
      bg: "#171512",
      surface: "#1f1c18",
      sidebar: "#100f0d",
      text: "#f2eee8",
    },
    preview: ["#171512", "#1f1c18", "#e8b366"],
  },
  {
    id: "rose",
    colors: {
      primary: "#e88da8",
      bg: "#171215",
      surface: "#1f181c",
      sidebar: "#100c0e",
      text: "#f3edf0",
    },
    preview: ["#171215", "#1f181c", "#e88da8"],
  },
  {
    id: "cyan",
    colors: {
      primary: "#65c8d8",
      bg: "#101518",
      surface: "#161d21",
      sidebar: "#0a0e10",
      text: "#edf3f5",
    },
    preview: ["#101518", "#161d21", "#65c8d8"],
  },
  {
    id: "monochrome",
    colors: {
      primary: "#e6e6e6",
      bg: "#161616",
      surface: "#1d1d1d",
      sidebar: "#101010",
      text: "#f0f0f0",
    },
    preview: ["#161616", "#1d1d1d", "#e6e6e6"],
  },
  {
    id: "dark",
    colors: {
      primary: "#346bf1",
      bg: "#000000",
      surface: "#111111",
      sidebar: "#000000",
      text: "#f5f5f5",
    },
    preview: ["#000000", "#111111", "#346bf1"],
  },
  {
    id: "daylight",
    colors: {
      primary: "#6355d9",
      bg: "#f7f7f5",
      surface: "#ffffff",
      sidebar: "#efeeeb",
      text: "#18181b",
    },
    preview: ["#f7f7f5", "#ffffff", "#6355d9"],
  },
];

export const THEME_COLOR_SWATCHES: Record<ThemeColorSlot, readonly string[]> = {
  primary: [
    "#b7a1e8",
    "#669df6",
    "#65c8d8",
    "#52c48c",
    "#9cd175",
    "#e8b366",
    "#e89566",
    "#e88da8",
    "#e6e6e6",
    "#6355d9",
  ],
  bg: [
    "#171717",
    "#181818",
    "#0e0f14",
    "#111614",
    "#171512",
    "#171215",
    "#101518",
    "#0b0b0c",
    "#f7f7f5",
    "#f2f4f8",
  ],
  surface: [
    "#1b1b1b",
    "#1e1e1e",
    "#13151d",
    "#171d1a",
    "#1f1c18",
    "#1f181c",
    "#161d21",
    "#232326",
    "#ffffff",
    "#f8f9fc",
  ],
  sidebar: [
    "#0e0e0e",
    "#141414",
    "#08090d",
    "#0b0f0d",
    "#100f0d",
    "#100c0e",
    "#0a0e10",
    "#050506",
    "#efeeeb",
    "#e8ebf2",
  ],
  text: [
    "#f0efed",
    "#ececec",
    "#f2f3f7",
    "#eef3f0",
    "#f2eee8",
    "#f3edf0",
    "#edf3f5",
    "#ffffff",
    "#18181b",
    "#1f2430",
  ],
};

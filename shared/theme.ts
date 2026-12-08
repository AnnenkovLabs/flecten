import { z } from "zod";

export const THEME_IDS = ["default", "minimalism", "obsidian-prism"] as const;
export type ThemeId = (typeof THEME_IDS)[number];

export const DEFAULT_THEME: ThemeId = "default";

export const ThemeIdSchema = z.enum(THEME_IDS);

import {
  THEME_COLOR_PRESETS,
  THEME_COLOR_SLOTS,
  THEME_DEFAULT_COLORS,
  type ThemeColorOverrides,
  type ThemeId,
} from "../../../../shared/theme";

export type ColorFormat = "hex" | "rgb" | "hsl";

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface HsvColor {
  h: number;
  s: number;
  v: number;
}

export interface HslColor {
  h: number;
  s: number;
  l: number;
}

export const MANAGED_THEME_CSS_VARS = [
  "color-scheme",
  "--bg",
  "--sidebar",
  "--panel",
  "--custom-shell-frame",
  "--surface",
  "--raised",
  "--raised-hover",
  "--text",
  "--text-body",
  "--text-2",
  "--muted",
  "--ink",
  "--warning",
  "--error",
  "--success",
  "--add",
  "--del",
  "--line",
  "--line-strong",
  "--primary",
  "--primary-end",
  "--primary-hover",
  "--on-primary",
] as const;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function hexDigit(code: number): number {
  if (code >= 48 && code <= 57) return code - 48;
  if (code >= 65 && code <= 70) return code - 55;
  if (code >= 97 && code <= 102) return code - 87;
  return -1;
}

/** Validates and normalizes `#rgb`, `rgb`, `#rrggbb`, or `rrggbb` to lowercase `#rrggbb`. */
export function parseHexColor(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  const body = trimmed.startsWith("#") ? trimmed.slice(1) : trimmed;
  if (body.length !== 3 && body.length !== 6) return null;
  let out = "#";
  for (let i = 0; i < body.length; i += 1) {
    const digit = hexDigit(body.charCodeAt(i));
    if (digit < 0) return null;
    const ch = digit.toString(16);
    out += body.length === 3 ? ch + ch : ch;
  }
  return out;
}

function splitNumericArgs(body: string): number[] | null {
  const parts: string[] = [];
  let token = "";
  for (let i = 0; i < body.length; i += 1) {
    const ch = body.charAt(i);
    if (ch === "," || ch === " " || ch === "\t" || ch === "/") {
      if (token.length > 0) {
        parts.push(token);
        token = "";
      }
    } else {
      token += ch;
    }
  }
  if (token.length > 0) parts.push(token);
  if (parts.length < 3 || parts.length > 4) return null;
  const values: number[] = [];
  for (let i = 0; i < 3; i += 1) {
    let part = parts[i] ?? "";
    if (part.endsWith("%")) part = part.slice(0, -1);
    else if (part.endsWith("deg")) part = part.slice(0, -3);
    if (part.length === 0) return null;
    const num = Number(part);
    if (!Number.isFinite(num)) return null;
    values.push(num);
  }
  return values;
}

/** Parses `#hex`, `rgb(...)`, or `hsl(...)` strings into lowercase `#rrggbb`. */
export function parseColorInput(raw: string): string | null {
  const hex = parseHexColor(raw);
  if (hex) return hex;
  const trimmed = raw.trim().toLowerCase();
  if ((trimmed.startsWith("rgb(") || trimmed.startsWith("rgba(")) && trimmed.endsWith(")")) {
    const start = trimmed.indexOf("(") + 1;
    const nums = splitNumericArgs(trimmed.slice(start, -1));
    if (!nums) return null;
    return rgbToHex({
      r: clamp(Math.round(nums[0] ?? 0), 0, 255),
      g: clamp(Math.round(nums[1] ?? 0), 0, 255),
      b: clamp(Math.round(nums[2] ?? 0), 0, 255),
    });
  }
  if ((trimmed.startsWith("hsl(") || trimmed.startsWith("hsla(")) && trimmed.endsWith(")")) {
    const start = trimmed.indexOf("(") + 1;
    const nums = splitNumericArgs(trimmed.slice(start, -1));
    if (!nums) return null;
    const h = (((nums[0] ?? 0) % 360) + 360) % 360;
    const s = clamp(nums[1] ?? 0, 0, 100);
    const l = clamp(nums[2] ?? 0, 0, 100);
    return rgbToHex(hslToRgb({ h, s, l }));
  }
  return null;
}

export function hexToRgb(hex: string): RgbColor {
  const normalized = parseHexColor(hex) ?? "#000000";
  const r = (hexDigit(normalized.charCodeAt(1)) << 4) | hexDigit(normalized.charCodeAt(2));
  const g = (hexDigit(normalized.charCodeAt(3)) << 4) | hexDigit(normalized.charCodeAt(4));
  const b = (hexDigit(normalized.charCodeAt(5)) << 4) | hexDigit(normalized.charCodeAt(6));
  return { r, g, b };
}

export function rgbToHex({ r, g, b }: RgbColor): string {
  const toByte = (value: number): string =>
    clamp(Math.round(value), 0, 255).toString(16).padStart(2, "0");
  return `#${toByte(r)}${toByte(g)}${toByte(b)}`;
}

export function rgbToHsv({ r, g, b }: RgbColor): HsvColor {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const delta = max - min;
  let h = 0;
  if (delta > 0) {
    if (max === rn) h = ((gn - bn) / delta) % 6;
    else if (max === gn) h = (bn - rn) / delta + 2;
    else h = (rn - gn) / delta + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  const s = max === 0 ? 0 : (delta / max) * 100;
  const v = max * 100;
  return { h, s, v };
}

export function hsvToRgb({ h, s, v }: HsvColor): RgbColor {
  const hue = ((h % 360) + 360) % 360;
  const sn = clamp(s, 0, 100) / 100;
  const vn = clamp(v, 0, 100) / 100;
  const c = vn * sn;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = vn - c;
  let rn = 0;
  let gn = 0;
  let bn = 0;
  if (hue < 60) [rn, gn, bn] = [c, x, 0];
  else if (hue < 120) [rn, gn, bn] = [x, c, 0];
  else if (hue < 180) [rn, gn, bn] = [0, c, x];
  else if (hue < 240) [rn, gn, bn] = [0, x, c];
  else if (hue < 300) [rn, gn, bn] = [x, 0, c];
  else [rn, gn, bn] = [c, 0, x];
  return {
    r: Math.round((rn + m) * 255),
    g: Math.round((gn + m) * 255),
    b: Math.round((bn + m) * 255),
  };
}

export function rgbToHsl({ r, g, b }: RgbColor): HslColor {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const delta = max - min;
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (delta > 0) {
    s = delta / (1 - Math.abs(2 * l - 1));
    if (max === rn) h = ((gn - bn) / delta) % 6;
    else if (max === gn) h = (bn - rn) / delta + 2;
    else h = (rn - gn) / delta + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h: Math.round(h), s: Math.round(s * 100), l: Math.round(l * 100) };
}

export function hslToRgb({ h, s, l }: HslColor): RgbColor {
  const hue = ((h % 360) + 360) % 360;
  const sn = clamp(s, 0, 100) / 100;
  const ln = clamp(l, 0, 100) / 100;
  const c = (1 - Math.abs(2 * ln - 1)) * sn;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = ln - c / 2;
  let rn = 0;
  let gn = 0;
  let bn = 0;
  if (hue < 60) [rn, gn, bn] = [c, x, 0];
  else if (hue < 120) [rn, gn, bn] = [x, c, 0];
  else if (hue < 180) [rn, gn, bn] = [0, c, x];
  else if (hue < 240) [rn, gn, bn] = [0, x, c];
  else if (hue < 300) [rn, gn, bn] = [x, 0, c];
  else [rn, gn, bn] = [c, 0, x];
  return {
    r: Math.round((rn + m) * 255),
    g: Math.round((gn + m) * 255),
    b: Math.round((bn + m) * 255),
  };
}

export function formatColor(hex: string, format: ColorFormat): string {
  const normalized = parseHexColor(hex) ?? "#000000";
  if (format === "hex") return normalized.toUpperCase();
  const rgb = hexToRgb(normalized);
  if (format === "rgb") return `rgb(${rgb.r}, ${rgb.g}, ${rgb.b})`;
  const hsl = rgbToHsl(rgb);
  return `hsl(${hsl.h}, ${hsl.s}%, ${hsl.l}%)`;
}

function linearChannel(channel: number): number {
  const norm = channel / 255;
  return norm <= 0.03928 ? norm / 12.92 : ((norm + 0.055) / 1.055) ** 2.4;
}

export function relativeLuminance(hex: string): number {
  const { r, g, b } = hexToRgb(hex);
  return 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b);
}

export function contrastRatio(foreground: string, background: string): number {
  const l1 = relativeLuminance(foreground);
  const l2 = relativeLuminance(background);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

/** Picks dark or light ink with higher WCAG contrast against `background`. */
export function pickOnColor(background: string): string {
  const darkInk = "#111116";
  const lightInk = "#f7f7f8";
  return contrastRatio(darkInk, background) >= contrastRatio(lightInk, background)
    ? darkInk
    : lightInk;
}

export function mixHex(first: string, second: string, weightFirst: number): string {
  const w = clamp(weightFirst, 0, 1);
  const a = hexToRgb(first);
  const b = hexToRgb(second);
  return rgbToHex({
    r: a.r * w + b.r * (1 - w),
    g: a.g * w + b.g * (1 - w),
    b: a.b * w + b.b * (1 - w),
  });
}

/** Keep derived secondary ink readable without changing the chosen primary ink or surfaces. */
export function readableSecondary(candidate: string, surfaces: string[]): string {
  const worst = (color: string): number =>
    Math.min(...surfaces.map((background) => contrastRatio(color, background)));
  if (worst(candidate) >= 4.5) return candidate;
  const dark = "#101014";
  const light = "#fafafb";
  const target = worst(dark) >= worst(light) ? dark : light;
  if (worst(target) < 4.5) return worst(candidate) > worst(target) ? candidate : target;

  for (let step = 1; step <= 32; step++) {
    const mixed = mixHex(candidate, target, 1 - step / 32);
    if (worst(mixed) >= 4.5) return mixed;
  }
  return target;
}

const dark = THEME_COLOR_PRESETS.find((preset) => preset.id === "dark");

/** The Dark palette follows the dark tokens of T3 Code to the value, so nothing of it is mixed. */
const DARK_VALUES: Record<string, string> = {
  "--primary-end": "#346bf1",
  "--primary-hover": "#4c7df3",
  "--on-primary": "#ffffff",
  "--raised": "#1a1a1a",
  "--raised-hover": "#1e1e1e",
  "--text-body": "#f5f5f5",
  "--text-2": "#a3a3a3",
  "--muted": "#8f8f8f",
  "--line": "rgba(255, 255, 255, 0.08)",
  "--line-strong": "rgba(255, 255, 255, 0.11)",
  "--warning": "#ffb900",
  "--error": "#ff6467",
  "--success": "#00d492",
  "--add": "#00d492",
  "--del": "#ff6467",
};

export function deriveThemeVariables(
  theme: ThemeId,
  overrides: ThemeColorOverrides,
): Record<string, string> {
  const defaults = THEME_DEFAULT_COLORS[theme];
  const primary = parseHexColor(overrides.primary);
  const bg = parseHexColor(overrides.bg);
  const surface = parseHexColor(overrides.surface);
  const sidebar = parseHexColor(overrides.sidebar);
  const text = parseHexColor(overrides.text);

  if (!primary && !bg && !surface && !sidebar && !text) return {};

  const effectiveBg = bg ?? defaults.bg;
  const effectiveSurface = surface ?? defaults.surface;
  const effectiveText = text ?? defaults.text;
  const light = relativeLuminance(effectiveBg) > 0.45;
  const baseSurface = surface ?? (light ? mixHex(effectiveBg, "#ffffff", 0.4) : effectiveSurface);
  const raised = mixHex(baseSurface, light ? "#000000" : "#ffffff", light ? 0.94 : 0.93);
  const raisedHover = mixHex(baseSurface, light ? "#000000" : "#ffffff", light ? 0.88 : 0.86);

  const vars: Record<string, string> = {};

  if (primary) {
    vars["--primary"] = primary;
    vars["--primary-end"] = mixHex(primary, "#000000", 0.86);
    vars["--primary-hover"] = light
      ? mixHex(primary, "#000000", 0.9)
      : mixHex(primary, "#ffffff", 0.84);
    vars["--on-primary"] = pickOnColor(primary);
  }

  if (bg || surface || sidebar || text) {
    vars["color-scheme"] = light ? "light" : "dark";
    if (light) {
      vars["--ink"] = "24, 24, 27";
      vars["--warning"] = "#784412";
      vars["--error"] = "#a72535";
      vars["--success"] = "#23634e";
      vars["--add"] = "#226341";
      vars["--del"] = "#a72535";
    }
  }

  if (bg) {
    vars["--bg"] = bg;
  }

  if (sidebar) {
    vars["--sidebar"] = sidebar;
    vars["--panel"] = sidebar;
    vars["--custom-shell-frame"] = sidebar;
  }

  if (surface || bg) {
    vars["--surface"] = baseSurface;
    vars["--raised"] = raised;
    vars["--raised-hover"] = raisedHover;
  }

  if (text || bg) {
    if (text) vars["--text"] = text;
    const ink = hexToRgb(effectiveText);
    vars["--text-body"] = `rgba(${ink.r}, ${ink.g}, ${ink.b}, 0.84)`;
    const surfaces = [effectiveBg, baseSurface, raised, raisedHover, sidebar ?? effectiveBg];
    vars["--text-2"] = readableSecondary(mixHex(effectiveText, effectiveBg, 0.72), surfaces);
    vars["--muted"] = readableSecondary(mixHex(effectiveText, effectiveBg, 0.54), surfaces);
    vars["--line"] = `rgba(${ink.r}, ${ink.g}, ${ink.b}, ${light ? "0.1" : "0.08"})`;
    vars["--line-strong"] = `rgba(${ink.r}, ${ink.g}, ${ink.b}, ${light ? "0.18" : "0.14"})`;
  }

  if (dark && THEME_COLOR_SLOTS.every((slot) => overrides[slot] === dark.colors[slot]))
    Object.assign(vars, DARK_VALUES);

  return vars;
}

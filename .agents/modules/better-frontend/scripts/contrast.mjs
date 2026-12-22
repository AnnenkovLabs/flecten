// WCAG 2 ratio and APCA (0.1.9, 0.0.98G-4g constants) for sRGB pairs.
const channel = (value) => Math.min(1, Math.max(0, value));

function fromOklch(l, c, h) {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S,
    -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S,
    -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S,
  ].map((v) => channel(v <= 0.0031308 ? 12.92 * v : 1.055 * channel(v) ** (1 / 2.4) - 0.055));
}

const unit = (text) => (text.endsWith("%") ? Number(text.slice(0, -1)) / 100 : Number(text));

/** Returns [red, green, blue, alpha] from 0 to 1. Accepts oklch() and every sRGB notation Bun parses. */
export function parseColor(text) {
  const value = text.trim().toLowerCase();
  let color;
  if (value.startsWith("oklch(") && value.endsWith(")")) {
    const parts = value.slice(6, -1).replaceAll("/", " ").split(" ").filter(Boolean);
    const chroma = parts[1]?.endsWith("%") ? unit(parts[1]) * 0.4 : Number(parts[1]);
    const hue = Number(parts[2]?.replace("deg", ""));
    color = [...fromOklch(unit(parts[0] ?? ""), chroma, hue), parts[3] ? unit(parts[3]) : 1];
  } else {
    const rgba = Bun.color(value, "[rgba]");
    color = Array.isArray(rgba) ? rgba.map((v) => v / 255) : [];
  }
  if (color.length !== 4 || !color.every(Number.isFinite))
    throw new Error(`Cannot read the colour "${text}". Use hex, rgb(), hsl() or oklch().`);
  return color;
}

const over = (top, base) => top.slice(0, 3).map((v, i) => v * top[3] + base[i] * (1 - top[3]));
const luminance = (rgb) => {
  const [r, g, b] = rgb.map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const apcaY = ([r, g, b]) => {
  const y = 0.2126729 * r ** 2.4 + 0.7151522 * g ** 2.4 + 0.072175 * b ** 2.4;
  return y > 0.022 ? y : y + (0.022 - y) ** 1.414;
};

export function contrast(foreground, background) {
  const back = over(parseColor(background), [1, 1, 1]);
  const front = over(parseColor(foreground), back);
  const [high, low] = [luminance(front), luminance(back)].sort((a, b) => b - a);
  const [text, base] = [apcaY(front), apcaY(back)];
  const raw =
    base > text
      ? (base ** 0.56 - text ** 0.57) * 1.14
      : (base ** 0.65 - text ** 0.62) * 1.14;
  const lc = Math.abs(raw) < 0.1 ? 0 : (raw - Math.sign(raw) * 0.027) * 100;
  return { ratio: (high + 0.05) / (low + 0.05), lc };
}

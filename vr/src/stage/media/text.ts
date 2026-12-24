import {
  createBoard,
  createTag,
  FELT,
  FRAME,
  INK,
  loadFonts,
  PAD,
  SANS,
  type Surface,
  wrap,
} from "../../surface";
import type { TextSpec } from "../protocol";

const luminance = (hex: string): number => {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

/** A sentence stands on a board, a short value hangs on a tag. */
export async function textSurface(spec: TextSpec): Promise<Surface> {
  await loadFonts(spec.text);
  const ink = `#${spec.color.toString(16).padStart(6, "0")}`;
  if ((luminance(ink) + 0.05) / (luminance(FELT) + 0.05) < 7)
    throw new Error(
      `text colour ${ink} cannot be read on dark felt; use a light colour such as ${INK}`,
    );
  const em = spec.size * 1000;
  const font = `${spec.weight} ${em}px ${SANS}`;
  const probe = document.createElement("canvas").getContext("2d")!;
  probe.font = font;
  const max = (spec.width ? spec.width * 1000 : spec.sentence ? 470 : 380) - 2 * em * 0.9;
  let rows = wrap(probe, spec.text, max);
  // The narrowest surface with the same number of rows, so that no row holds a single word.
  let [low, high] = [max * 0.4, max];
  for (let i = 0; i < 8 && rows.length > 1; i++) {
    const middle = (low + high) / 2;
    const tried = wrap(probe, spec.text, middle);
    if (tried.length > rows.length) low = middle;
    else [high, rows] = [middle, tried];
  }
  const line = em * 1.3;
  const widest = Math.max(...rows.map((row) => probe.measureText(row).width));
  const width = widest + 2 * Math.max(PAD, em * 0.95);
  const height = rows.length * line + 2 * Math.max(PAD * 0.9, em * 0.78);
  const around = spec.sentence ? 2 * FRAME : 0;
  return (spec.sentence ? createBoard : createTag)({
    width: width + around,
    height: height + around,
    paint({ g, w, h }) {
      g.font = font;
      g.fillStyle = ink;
      g.textAlign = "center";
      g.textBaseline = "middle";
      rows.forEach((row, i) => {
        g.fillText(row, w / 2, h / 2 + (i - (rows.length - 1) / 2) * line);
      });
    },
  });
}

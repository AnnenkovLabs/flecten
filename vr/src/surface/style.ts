/** Palette, fonts and sizes of every surface that carries text. Lengths are millimetres. */
import "@fontsource/nunito/600.css";
import "@fontsource/nunito/800.css";
import "@fontsource/jetbrains-mono/500.css";
import "@fontsource/jetbrains-mono/700.css";

export const SANS = '"Nunito", system-ui, sans-serif';
export const MONO = '"JetBrains Mono", ui-monospace, monospace';

export const FELT = "#2a2230";
/** A sunk field on the felt: input line, quoted command. */
export const WELL = "#1e1824";
export const INK = "#f6ead6";
export const SOFT = "#c9b8a8";
export const GRAPHITE = "#1b1a20";
export const AMBER = "#e8a45c";
export const CORAL = "#ee8b79";
export const MOSS = "#9dbd87";
export const PLUM = "#4b3e58";

/** Wool patches: what they are made of and what is written on them. */
export const TONES = {
  amber: { wool: AMBER, ink: GRAPHITE },
  moss: { wool: MOSS, ink: GRAPHITE },
  coral: { wool: CORAL, ink: GRAPHITE },
  plum: { wool: PLUM, ink: INK },
} as const;
export type Tone = keyof typeof TONES;

/** Strips behind lines of code, dark enough for light letters. */
export const STRIPS = { removed: "#5b2830", added: "#2d4129", marked: "#57401f" } as const;
export const CODE = {
  keyword: "#d3bfff",
  string: "#c2e0a3",
  number: "#f6c289",
  comment: "#bfb1a2",
  name: "#b0d9ea",
} as const;

/** Letter sizes (em) for surfaces within arm's reach, 0.5 m away. Scale up with distance. */
export const TYPE = { heading: 18, strong: 14, body: 12.5, small: 11, code: 11 } as const;

/** Canvas pixels per millimetre. */
export const DENSITY = 3.2;
export const FRAME = 12;
export const STITCH = 5;
/** Where content may start, from the inner edge of a frame: past the stitch plus one line of air. */
export const PAD = 14;

const FACES = [
  `600 48px Nunito`,
  `800 48px Nunito`,
  `500 48px "JetBrains Mono"`,
  `700 48px "JetBrains Mono"`,
];

/** Canvas text does not fetch fonts by itself, and each script is its own subset. */
export async function loadFonts(text = "Aaü Жжіїєґ"): Promise<void> {
  await Promise.all(FACES.map((font) => document.fonts.load(font, text)));
}

const waiting = new Set<() => void>();
let loaded = false;
void loadFonts().finally(() => {
  loaded = true;
  for (const redraw of waiting) redraw();
  waiting.clear();
});

/** Runs `redraw` once more when the bundled fonts arrive. */
export function whenFonts(redraw: () => void): void {
  if (!loaded) waiting.add(redraw);
}

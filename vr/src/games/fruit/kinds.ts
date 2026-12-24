// What flies, and how each one looks outside and in, sounds and splashes. Big, to be cut with a whole arm: a
// shape and its skin are drawn small and `grow` scales the lot to the size it has in play.

/** Which skin and which cut face the shader draws. */
export const SKIN = {
  melon: 0,
  pineapple: 1,
  coconut: 2,
  citrus: 3,
  apple: 4,
  kiwi: 5,
  peach: 6,
  strawberry: 7,
  dragon: 8,
  banana: 9,
  pomegranate: 10,
} as const;
export const FLESH = {
  melon: 0,
  pineapple: 1,
  coconut: 2,
  citrus: 3,
  apple: 4,
  kiwi: 5,
  peach: 6,
  strawberry: 7,
  dragon: 8,
  banana: 9,
  pomegranate: 10,
} as const;

export type Voice = "cutSoft" | "cutCrisp" | "cutShell";
export type Power = "ice" | "frenzy" | "double";

export interface Kind {
  name: string;
  /** Half width and half height of the shape as drawn, in its own space; times `grow` they are metres. */
  r: number;
  h: number;
  /** How much larger than drawn it flies: seeds, stripes, leaves and stems scale with it. */
  grow: number;
  /** 1 an ellipsoid, lower is blunter, higher pointier. */
  blunt: number;
  /** Wider at the top (positive) or at the bottom. */
  taper: number;
  /** How deep the ends are pressed in, as a share of the height. */
  dent: number;
  /** Metres the ends are bent aside. */
  bend: number;
  skin: number;
  flesh: number;
  /** Skin, second skin tone, juice: sRGB. */
  tone: number;
  tint: number;
  juice: number;
  voice: Voice;
  /** 0 small, 1 middling, 2 big: resistance, spray and points. */
  big: 0 | 1 | 2;
  /** Light of its own, for the special bananas. */
  glow: number;
  power?: Power;
}

const kind = (
  name: string,
  [r, h]: readonly [number, number],
  [blunt, taper, dent, bend]: readonly [number, number, number, number],
  look: keyof typeof SKIN & keyof typeof FLESH,
  [tone, tint, juice]: readonly [number, number, number],
  voice: Voice,
  big: 0 | 1 | 2,
  /** Metres across in play; for a banana, its length. */
  across: number,
): Kind => ({
  name,
  r,
  h,
  grow: across / (2 * (look === "banana" ? h : r)),
  blunt,
  taper,
  dent,
  bend,
  skin: SKIN[look],
  flesh: FLESH[look],
  tone,
  tint,
  juice,
  voice,
  big,
  glow: 0,
});

const PLAIN = [1, 0, 0, 0] as const;
const BANANA = [0.55, 0.05, 0, -0.055] as const;
const banana = (name: string, tone: number, tint: number, juice: number): Kind =>
  kind(name, [0.028, 0.118], BANANA, "banana", [tone, tint, juice], "cutSoft", 1, 0.48);

export const KINDS: readonly Kind[] = [
  kind(
    "watermelon",
    [0.152, 0.177],
    PLAIN,
    "melon",
    [0x6fae3c, 0x164d1c, 0xf0243a],
    "cutSoft",
    2,
    0.48,
  ),
  kind(
    "pineapple",
    [0.077, 0.117],
    [0.55, -0.04, 0, 0],
    "pineapple",
    [0xdf9c24, 0x6d6c1f, 0xffd022],
    "cutCrisp",
    2,
    0.33,
  ),
  kind(
    "coconut",
    [0.075, 0.084],
    [1.08, 0.04, 0, 0],
    "coconut",
    [0x7a4e2c, 0x2e1a0d, 0xfff4e2],
    "cutShell",
    2,
    0.33,
  ),
  kind(
    "orange",
    [0.052, 0.05],
    [1, 0, 0.06, 0],
    "citrus",
    [0xff8a00, 0xe86400, 0xff9c10],
    "cutSoft",
    1,
    0.29,
  ),
  kind(
    "lemon",
    [0.039, 0.048],
    [1.32, 0, 0, 0],
    "citrus",
    [0xffd60a, 0xe0b400, 0xfff03a],
    "cutSoft",
    0,
    0.22,
  ),
  kind(
    "lime",
    [0.034, 0.039],
    [1.1, 0, 0, 0],
    "citrus",
    [0x55b31a, 0x2f7a0e, 0xbcf23a],
    "cutSoft",
    0,
    0.21,
  ),
  kind(
    "red apple",
    [0.052, 0.05],
    [0.9, 0.09, 0.16, 0],
    "apple",
    [0xc8101c, 0xf2b02c, 0xf8dc52],
    "cutCrisp",
    1,
    0.29,
  ),
  kind(
    "green apple",
    [0.052, 0.05],
    [0.9, 0.09, 0.16, 0],
    "apple",
    [0x7fc21c, 0xc6dc4a, 0xd4ee4e],
    "cutCrisp",
    1,
    0.29,
  ),
  kind("kiwi", [0.034, 0.043], PLAIN, "kiwi", [0x7c5a2a, 0x4a3414, 0x8ad81e], "cutSoft", 0, 0.21),
  kind(
    "peach",
    [0.05, 0.048],
    [0.95, 0, 0.1, 0],
    "peach",
    [0xffa63a, 0xc82a34, 0xffaa2c],
    "cutSoft",
    1,
    0.29,
  ),
  kind(
    "strawberry",
    [0.033, 0.04],
    [1.12, 0.34, 0, 0],
    "strawberry",
    [0xdc0f26, 0xffd34a, 0xff2442],
    "cutSoft",
    0,
    0.21,
  ),
  kind(
    "dragon fruit",
    [0.056, 0.0686],
    [0.92, 0, 0, 0],
    "dragon",
    [0xe6147a, 0x8ec83a, 0xff2e9a],
    "cutSoft",
    1,
    0.31,
  ),
  banana("banana", 0xffd21c, 0x8a6a14, 0xffd830),
  { ...banana("ice banana", 0x8fdcff, 0xf4fdff, 0x9fe4ff), glow: 0.6, power: "ice" },
  { ...banana("frenzy banana", 0xff5a14, 0xffc21c, 0xff8a1c), glow: 0.6, power: "frenzy" },
  { ...banana("double banana", 0x8a3cf0, 0xffc83c, 0xd08cff), glow: 0.6, power: "double" },
];

export const WATERMELON = 0;
export const PINEAPPLE = 1;
export const BANANA_KIND = 12;
export const SPECIAL: Record<Power, number> = { ice: 13, frenzy: 14, double: 15 };

/** The radius that stands for the whole fruit, in metres. */
export const girth = (kind: Kind): number => ((kind.r * 2 + kind.h) / 3) * kind.grow;

/** The one of the finale: it is never cut in two, only gashed until it bursts. */
export const POMEGRANATE: Kind = kind(
  "pomegranate",
  [0.162, 0.15],
  [0.9, 0.03, 0.05, 0],
  "pomegranate",
  [0xa80f22, 0xd8782c, 0xd8062c],
  "cutShell",
  2,
  0.55,
);

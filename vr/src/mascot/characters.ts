// From the owner's plush mascots (reference-mascot/characters.ts and shapes.glsl).
export interface Character {
  /** Outline index in sdf.ts. */
  outline: number;
  base: number;
  /** Shadow colour: deeper and more saturated than the base, never grey. */
  shade: number;
  light: number;
  /** Half thickness, rounding radius, middle bulge. */
  body: readonly [number, number, number];
  /** Face centre y and half gap between the eyes. */
  face: readonly [number, number];
  /** Right arm in the body plane, shoulder then hand. Radius 0 means the outline already has the limb. */
  arm: { shoulder: readonly [number, number]; hand: readonly [number, number]; radius: number };
  /** Arm elevation and forward swing at rest, where the sewn shape is not the one to keep. */
  relaxed?: { lift: number; reach: number };
  /** Puffed all over, with points that thin out, rather than cut from a slab. */
  stuffed?: boolean;
  /** The plush behind, low on the back: half the distance between its two halves, height, half width of one. */
  cushions?: readonly [number, number, number];
  /** Outlines with no lower points get two stubby feet. */
  feet: boolean;
}

export const CHARACTERS = {
  circle: {
    outline: 0,
    base: 0x56b8de,
    shade: 0x13489a,
    light: 0xbdeeff,
    body: [0.84, 0.84, 0],
    face: [0.03, 0.22],
    arm: { shoulder: [0.62, -0.1], hand: [1.1, -0.34], radius: 0.15 },
    cushions: [0.27, -0.46, 0.44],
    feet: true,
  },
  square: {
    outline: 1,
    base: 0xc23cb4,
    shade: 0x5d1280,
    light: 0xf59be8,
    body: [0.62, 0.44, 0.12],
    face: [0.04, 0.23],
    arm: { shoulder: [0.56, -0.1], hand: [1.04, -0.36], radius: 0.14 },
    cushions: [0.27, -0.46, 0.43],
    feet: true,
  },
  hexagon: {
    outline: 2,
    base: 0xf2604f,
    shade: 0xa81a40,
    light: 0xffb59b,
    body: [0.68, 0.44, 0.2],
    face: [0.02, 0.22],
    arm: { shoulder: [0.64, -0.1], hand: [1.12, -0.34], radius: 0.14 },
    cushions: [0.27, -0.46, 0.44],
    feet: true,
  },
  diamond: {
    outline: 3,
    base: 0x2c78ee,
    shade: 0x14229c,
    light: 0x92bfff,
    body: [0.58, 0.46, 0.06],
    face: [0.02, 0.21],
    arm: { shoulder: [0.42, 0], hand: [1.02, 0], radius: 0 },
    cushions: [0.26, -0.44, 0.42],
    feet: true,
  },
  triangle: {
    outline: 4,
    base: 0xf19a1c,
    shade: 0xb83a0a,
    light: 0xffd47c,
    body: [0.6, 0.38, 0.1],
    face: [-0.1, 0.2],
    arm: { shoulder: [0.4, -0.3], hand: [0.94, -0.48], radius: 0.14 },
    cushions: [0.27, -0.56, 0.42],
    feet: true,
  },
  ring: {
    outline: 5,
    base: 0x2fc255,
    shade: 0x066a48,
    light: 0x9cf0a0,
    body: [0.5, 0.36, 0.06],
    face: [0.01, 0.21],
    arm: { shoulder: [0.62, -0.12], hand: [1.1, -0.38], radius: 0.14 },
    cushions: [0.26, -0.38, 0.42],
    feet: true,
  },
  star: {
    outline: 6,
    base: 0xf8c61a,
    shade: 0xc96600,
    light: 0xffee98,
    body: [0.44, 0.26, 0.12],
    face: [-0.03, 0.2],
    arm: { shoulder: [0.3, 0.03], hand: [0.92, 0.2], radius: 0 },
    relaxed: { lift: -0.33, reach: 0.04 },
    cushions: [0.27, -0.5, 0.44],
    stuffed: true,
    feet: false,
  },
  ghost: {
    outline: 7,
    base: 0xece7e2,
    shade: 0x8077ae,
    light: 0xffffff,
    body: [0.5, 0.24, 0.12],
    face: [0.22, 0.22],
    arm: { shoulder: [0.5, -0.08], hand: [0.98, -0.26], radius: 0.13 },
    cushions: [0.27, -0.45, 0.43],
    feet: false,
  },
} satisfies Record<string, Character>;

export type MascotShape = keyof typeof CHARACTERS;

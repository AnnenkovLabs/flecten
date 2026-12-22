import type { LinesLine } from "../../../../../shared/lines";

export type MascotShape = LinesLine["shape"];

/** One mascot: its outline index in shapes.glsl, plush colours and where the face sits. Colours live here on purpose. */
export interface Character {
  outline: number;
  base: readonly [number, number, number];
  /** Shadow colour: deeper and more saturated than the base, never grey. */
  shade: readonly [number, number, number];
  light: readonly [number, number, number];
  /** Half thickness, rounding radius (the outline is the core shape grown by it), middle bulge, silhouette darkening. */
  body: readonly [number, number, number, number];
  /** Face centre x and y, half gap between the eyes, eye size. */
  face: readonly [number, number, number, number];
}

function hex(value: number): [number, number, number] {
  return [(value >> 16) / 255, ((value >> 8) & 255) / 255, (value & 255) / 255];
}

export const characters: Record<MascotShape, Character> = {
  circle: {
    outline: 0,
    base: hex(0x56b8de),
    shade: hex(0x13489a),
    light: hex(0xbdeeff),
    body: [0.84, 0.84, 0, 0],
    face: [0, 0.03, 0.22, 1],
  },
  square: {
    outline: 1,
    base: hex(0xc23cb4),
    shade: hex(0x5d1280),
    light: hex(0xf59be8),
    body: [0.62, 0.44, 0.12, 0],
    face: [0, 0.04, 0.23, 1],
  },
  hexagon: {
    outline: 2,
    base: hex(0xf2604f),
    shade: hex(0xa81a40),
    light: hex(0xffb59b),
    body: [0.68, 0.44, 0.2, 0],
    face: [0, 0.02, 0.22, 1],
  },
  diamond: {
    outline: 3,
    base: hex(0x2c78ee),
    shade: hex(0x14229c),
    light: hex(0x92bfff),
    body: [0.58, 0.46, 0.06, 0],
    face: [0, 0.02, 0.21, 1],
  },
  triangle: {
    outline: 4,
    base: hex(0xf19a1c),
    shade: hex(0xb83a0a),
    light: hex(0xffd47c),
    body: [0.6, 0.38, 0.1, 0],
    face: [0, -0.1, 0.2, 1],
  },
  ring: {
    outline: 5,
    base: hex(0x2fc255),
    shade: hex(0x066a48),
    light: hex(0x9cf0a0),
    body: [0.5, 0.36, 0.06, 0],
    face: [0, 0.01, 0.21, 1],
  },
  star: {
    outline: 6,
    base: hex(0xf8c61a),
    shade: hex(0xc96600),
    light: hex(0xffee98),
    body: [0.44, 0.26, 0.12, 0],
    face: [0, -0.03, 0.2, 1],
  },
  ghost: {
    outline: 7,
    base: hex(0xece7e2),
    shade: hex(0x8077ae),
    light: hex(0xffffff),
    body: [0.5, 0.24, 0.12, 1],
    face: [0, 0.22, 0.22, 1],
  },
};

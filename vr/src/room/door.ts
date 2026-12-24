/** A panelled door on a wall: its frame, the leaf that turns, and a wreath for a place with no door. */
import { ConeGeometry, SphereGeometry, TorusGeometry } from "three";
import type { Builder, Group, Look } from "./builder";
import { seeded, softBox } from "./geometry";

export const DOOR = { width: 0.84, height: 2 } as const;
/** The leaf stands this far in front of the wall it is on; signs and hit boxes use it. */
export const LEAF_FRONT = 0.058;

/** Where a door stands: the middle of its sill on the wall, and the yaw that turns +z into the room. */
export interface DoorAt {
  x: number;
  z: number;
  yaw: number;
}

/** A point of the door's own space (x to its right, z out of the wall) in the space of its place. */
export function onDoor(at: DoorAt, x: number, y: number, z: number): [number, number, number] {
  const c = Math.cos(at.yaw);
  const s = Math.sin(at.yaw);
  return [at.x + x * c + z * s, y, at.z - x * s + z * c];
}

const FRAME = 0x6e4a35;
const LEAF = 0x7a5036;
const BRASS = 0xd2a352;

type Adder = (
  size: [number, number, number],
  offset: [number, number, number],
  look: Look,
  radius?: number,
  cell?: number,
) => void;

const adder =
  (builder: Builder, at: DoorAt): Adder =>
  (size, offset, look, radius = 0.012, cell = 0.14) => {
    const parts = softBox(...size, radius, cell).map((part) => part.translate(...offset));
    builder.add(parts, { ...look, at: [at.x, 0, at.z], turn: [0, at.yaw, 0] });
  };

export function doorFrame(builder: Builder, at: DoorAt): void {
  const add = adder(builder, at);
  const wood: Look = { color: FRAME, texture: "wood" };
  const { width, height } = DOOR;
  for (const side of [-1, 1])
    add([0.066, height + 0.05, 0.08], [side * (width / 2 + 0.029), (height + 0.05) / 2, 0.04], {
      ...wood,
      grainTurn: true,
    });
  add([width + 0.17, 0.085, 0.092], [0, height + 0.05, 0.044], wood);
  add([width + 0.02, 0.018, 0.07], [0, 0.009, 0.03], { ...wood, color: 0x54382a }, 0.006);
}

/** The leaf with two felt panels in `felt` and a brass handle, as the loose parts `group`. */
export function doorLeaf(builder: Builder, at: DoorAt, felt: number, group: Group): void {
  const add = adder(builder, at);
  const { width, height } = DOOR;
  const wood: Look = { color: LEAF, texture: "wood", grainTurn: true, group, loose: true };
  add([width - 0.01, height - 0.02, 0.036], [0, height / 2 + 0.008, 0.032], wood, 0.008, 0.12);
  // Two raised panels of felted wool, framed by a wooden bead.
  for (const [y, h] of [
    [0.55, 0.76],
    [1.45, 0.82],
  ] as const) {
    add([width - 0.18, h + 0.05, 0.012], [0, y, 0.052], { ...wood, color: FRAME }, 0.006);
    const wool: Look = { color: felt, texture: "wool", group, loose: true };
    // A leaf throws no baked shadow on itself, so the dip round each panel is painted.
    add([width - 0.23, h, 0.014], [0, y, 0.056], { ...wool, shade: () => 0.72 });
    add(
      [width - 0.33, h - 0.1, 0.016],
      [0, y, 0.062],
      {
        ...wool,
        shade: (p) => 0.92 + 0.16 * Math.min(1, Math.max(0, (p.y - y) / h + 0.5)),
      },
      0.008,
      0.1,
    );
  }
  const brass: Look = { color: BRASS, group, loose: true };
  add([0.032, 0.14, 0.008], [width / 2 - 0.065, 1.02, 0.064], brass, 0.003);
  for (const [r, z] of [
    [0.01, 0.075],
    [0.028, 0.096],
  ] as const) {
    const knob = new SphereGeometry(r, 16, 10).translate(width / 2 - 0.065, 1.04, z);
    builder.add(knob, { ...brass, at: [at.x, 0, at.z], turn: [0, at.yaw, 0] });
  }
}

/** A wreath of fir sprigs with berries and a red bow. */
export function wreath(builder: Builder, at: DoorAt, group: Group): void {
  const place = { at: [at.x, 0, at.z] as const, turn: [0, at.yaw, 0] as const };
  const y = 1.45;
  const loose: Pick<Look, "group" | "loose"> = { group, loose: true };
  const random = seeded(31);
  const greens = [0x3d6247, 0x4f7a52, 0x6b9462, 0x456d4b];
  for (let i = 0; i < 120; i++) {
    const a = (i / 120) * Math.PI * 2;
    const r = 0.155 + random() * 0.05;
    const out = (random() - 0.5) * 1.7;
    // Every sprig lies along the ring, splayed to one side or the other.
    const sprig = new ConeGeometry(0.014 + random() * 0.006, 0.075 + random() * 0.035, 4)
      .rotateX((random() - 0.3) * 0.5)
      .rotateZ(a + out)
      .translate(Math.cos(a) * r, y + Math.sin(a) * r, 0.04 + random() * 0.035);
    builder.add(sprig, { color: greens[i % greens.length]!, ...place, ...loose });
  }
  for (let i = 0; i < 7; i++) {
    const a = (i / 7) * Math.PI * 2 + 0.5;
    const r = 0.165 + random() * 0.03;
    for (const [dx, dy] of [
      [0, 0],
      [0.022, -0.008],
    ] as const) {
      const berry = new SphereGeometry(0.012, 8, 6).translate(
        Math.cos(a) * r + dx,
        y + Math.sin(a) * r + dy,
        0.09,
      );
      builder.add(berry, { color: 0xc4493c, ...place, ...loose });
    }
  }
  const red: Look = { color: 0xc4493c, ...place, ...loose };
  const low = y - 0.19;
  for (const side of [-1, 1]) {
    const bow = new TorusGeometry(0.028, 0.009, 6, 14)
      .scale(1.3, 0.8, 1)
      .rotateZ(side * 0.35)
      .translate(side * 0.038, low, 0.105);
    builder.add(bow, red);
    const tail = new ConeGeometry(0.017, 0.1, 4)
      .scale(1, 1, 0.3)
      .rotateZ(side * 0.4)
      .translate(side * 0.028, low - 0.052, 0.1);
    builder.add(tail, red);
  }
  builder.add(new SphereGeometry(0.016, 8, 6).translate(0, low, 0.108), red);
}

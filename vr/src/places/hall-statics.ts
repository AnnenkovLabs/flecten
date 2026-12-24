/** The landing with the doors. The person is at the origin and faces -z. */
import {
  CatmullRomCurve3,
  CylinderGeometry,
  SphereGeometry,
  TorusGeometry,
  TubeGeometry,
  Vector3,
} from "three";
import { Builder } from "../room/builder";
import { type DoorAt, doorFrame, doorLeaf, wreath } from "../room/door";
import { lathe, softBox } from "../room/geometry";
import { wall } from "../room/shell";
import { ceiling, floor, lampStand, roundWindow, timber } from "./parts";
import type { PointLight } from "./statics";

export const DOORS = 6;
/** From the person to the wall the doors are in. */
const RADIUS = 2.55;
const STEP = (21.6 * Math.PI) / 180;
const CORNER_RADIUS = RADIUS / Math.cos(STEP / 2);
const BACK = 1.3;
const PLASTER = 0x86667f;
const WAINSCOT = 0x6a4632;
/** The places of the doors from the middle outwards: the project opened last gets the first. */
export const DOOR_ORDER = [2, 3, 1, 4, 0, 5] as const;
/** Each door's felt, by place. */
export const DOOR_FELTS = [0x3d6472, 0xa87440, 0x7c68a8, 0x5f7a50, 0xa04f44, 0x70497e] as const;

/** Where the door at place `i` stands, left to right. */
export function doorSpot(i: number): DoorAt {
  const angle = (i - (DOORS - 1) / 2) * STEP;
  return { x: Math.sin(angle) * RADIUS, z: -Math.cos(angle) * RADIUS, yaw: -angle };
}
const corner = (i: number): [number, number] => {
  const angle = (i - DOORS / 2) * STEP;
  return [Math.sin(angle) * CORNER_RADIUS, -Math.cos(angle) * CORNER_RADIUS];
};
/** A lantern hangs this far in front of its door. */
export const lanternAt = (i: number): [number, number, number] => {
  const { x, z, yaw } = doorSpot(i);
  return [x + Math.sin(yaw) * 0.14, 2.14, z + Math.cos(yaw) * 0.14];
};
export const HALL_LAMP = [1.98, 1.42, -0.72] as const;
export const HALL_WINDOW = { at: [0, 2.56, -2.55] as const, radius: 0.18 };

/** Little bulbs in swags under the timber over the doors. */
export const HALL_BULBS: ReadonlyArray<[number, number, number]> = (() => {
  const points: Array<[number, number, number]> = [];
  for (let i = 0; i < DOORS; i++) {
    const [ax, az] = corner(i);
    const [bx, bz] = corner(i + 1);
    for (let k = 0; k < 5; k++) {
      const t = (k + 0.5) / 5;
      const sag = Math.sin(t * Math.PI) * 0.045;
      const x = (ax + (bx - ax) * t) * 0.962;
      const z = (az + (bz - az) * t) * 0.962;
      // Over the lanterns the string is drawn up.
      points.push([x, 2.27 - (k === 2 ? 0.004 : sag), z]);
    }
  }
  return points;
})();

export const HALL_LIGHTS: readonly PointLight[] = [
  { at: [...HALL_LAMP], color: [0.85, 0.55, 0.32], layer: 0, floor: 0.12, radius: 0.12, rays: 10 },
  // The light of the house behind the person.
  { at: [-0.3, 2.45, 0.3], color: [1.15, 0.82, 0.6], layer: 0, floor: 0.5, radius: 0.3, rays: 10 },
  { at: [0, 2.56, -2.42], color: [0.1, 0.16, 0.42], layer: 0, floor: 0.1, radius: 0.14, rays: 4 },
  ...Array.from({ length: DOORS }, (_, i): PointLight => {
    const k = i === DOOR_ORDER[0] ? 2.4 : 1;
    return {
      at: lanternAt(i),
      color: [0.056 * k, 0.036 * k, 0.016 * k],
      layer: 1,
      floor: 0.035,
      radius: 0.04,
      rays: 4,
    };
  }),
  ...HALL_BULBS.map(
    (at): PointLight => ({
      at,
      color: [0.011, 0.0055, 0.002],
      layer: 1,
      floor: 0.02,
      radius: 0.01,
      rays: 1,
      small: true,
    }),
  ),
];

function walls(builder: Builder): void {
  const [lx, lz] = corner(0);
  const [rx, rz] = corner(DOORS);
  wall(builder, [lx, BACK], [lx, lz], 0x7d607a);
  for (let i = 0; i < DOORS; i++) wall(builder, corner(i), corner(i + 1), PLASTER);
  wall(builder, [rx, rz], [rx, BACK], 0x7d607a);
  wall(builder, [rx, BACK], [lx, BACK], 0x76596f);
  for (let i = 0; i < DOORS; i++) {
    const { x, z, yaw } = doorSpot(i);
    const [ax, az] = corner(i);
    const [bx, bz] = corner(i + 1);
    const length = Math.hypot(bx - ax, bz - az);
    // The timber over the doors, and a skirting in the gaps between them.
    timber(
      builder,
      [length + 0.03, 0.095, 0.075],
      [x + Math.sin(yaw) * 0.035, 2.33, z + Math.cos(yaw) * 0.035],
      yaw,
    );
    // Walnut panelling to the height of a chair back, with its rail.
    const middle = (up: number, out: number): [number, number, number] => [
      x + Math.sin(yaw) * out,
      up,
      z + Math.cos(yaw) * out,
    ];
    timber(builder, [length, 0.86, 0.02], middle(0.43, 0.006), yaw, WAINSCOT);
    timber(builder, [length, 0.05, 0.05], middle(0.875, 0.012), yaw);
  }
  for (const [x, z] of [corner(0), corner(DOORS)])
    timber(builder, [0.11, 2.8, 0.11], [x * 0.985, 1.4, z]);
  for (const z of [-1.55, -0.35, 0.85]) timber(builder, [4.75, 0.13, 0.15], [0, 2.735, z]);
  for (const side of [-1, 1])
    timber(
      builder,
      [BACK - lz, 0.09, 0.03],
      [side * (rx - 0.012), 0.045, (BACK + lz) / 2],
      Math.PI / 2,
    );
  const wire = HALL_BULBS.map(([x, y, z]) => new Vector3(x, y + 0.018, z));
  builder.add(new TubeGeometry(new CatmullRomCurve3(wire), 150, 0.003, 3), { color: 0x2f2a24 });
}

/** A braided runner from behind the person towards the doors. */
function runner(builder: Builder): void {
  const bands = [0x6a4f72, 0xc4b198, 0x8a7287, 0xa8705a, 0x8a7287, 0xc4b198, 0x6a4f72];
  const width = 0.13;
  bands.forEach((color, i) => {
    const x = (i - bands.length / 2) * width;
    builder.add(
      softBox(width, 0.014, 2.6, 0.006, 0.2).map((part) =>
        part.translate(x + width / 2, 0.006, -0.55),
      ),
      { color, texture: "wool", lit: 0.02 },
    );
  });
  // Fringe at both ends.
  for (const z of [-1.88, 0.78])
    for (let k = 0; k < 24; k++)
      builder.add(softBox(0.014, 0.006, 0.07, 0.002, 0.2), {
        color: 0xd9c8a8,
        at: [-0.44 + k * 0.038, 0.006, z],
      });
}

/** Coats on pegs and boots under them, by the left wall. */
function coats(builder: Builder): void {
  const x = corner(0)[0];
  timber(builder, [0.95, 0.09, 0.045], [x + 0.025, 1.63, -0.42], Math.PI / 2, 0x6e4a35);
  for (const z of [-0.78, -0.42, -0.06])
    builder.add(new CylinderGeometry(0.012, 0.014, 0.09, 10).rotateZ(Math.PI / 2), {
      color: 0xb98a5a,
      texture: "wood",
      at: [x + 0.085, 1.61, z],
    });
  const coat = (z: number, color: number, length: number): void => {
    const body = lathe(
      [
        [0, -length],
        [0.21, -length],
        [0.19, -length + 0.06],
        [0.15, -length * 0.55],
        [0.165, -0.16],
        [0.11, -0.07],
        [0.045, -0.01],
        [0, 0],
      ],
      28,
      (angle) => 1 + 0.07 * Math.sin(angle * 9),
    ).scale(0.42, 1, 1);
    builder.add(body, { color, texture: "wool", at: [x + 0.1, 1.6, z] });
    for (const side of [-1, 1])
      builder.add(
        lathe(
          [
            [0, -0.56],
            [0.045, -0.555],
            [0.055, -0.1],
            [0, 0],
          ],
          14,
        ),
        { color, texture: "wool", at: [x + 0.11, 1.5, z + side * 0.15], turn: [-side * 0.1, 0, 0] },
      );
  };
  coat(-0.74, 0x6a8a6d, 0.82);
  coat(-0.1, 0x9a525c, 0.7);
  builder.add(new TorusGeometry(0.07, 0.028, 8, 24), {
    color: 0xe8a45c,
    texture: "wool",
    at: [x + 0.11, 1.52, -0.1],
    turn: [0, Math.PI / 2, 0],
  });
  builder.add(softBox(0.36, 0.014, 0.8, 0.006, 0.2), {
    color: 0x6a5344,
    texture: "wool",
    at: [x + 0.22, 0.008, -0.42],
  });
  for (const [z, color] of [
    [-0.72, 0x5a3c2b],
    [-0.57, 0x5a3c2b],
    [-0.24, 0x8a3f38],
    [-0.11, 0x8a3f38],
  ] as const) {
    const shaft = lathe(
      [
        [0, 0],
        [0.054, 0],
        [0.047, 0.12],
        [0.056, 0.27],
        [0.064, 0.29],
        [0.048, 0.292],
        [0, 0.26],
      ],
      20,
    );
    builder.add(shaft, { color, at: [x + 0.17, 0.015, z] });
    builder.add(softBox(0.16, 0.07, 0.1, 0.03, 0.2), { color, at: [x + 0.23, 0.052, z] });
  }
}

/** A lantern on a brass arm over each door; its glass glows at runtime. */
function lanterns(builder: Builder): void {
  for (let i = 0; i < DOORS; i++) {
    const [x, y, z] = lanternAt(i);
    const { yaw } = doorSpot(i);
    const brass = { color: 0x9a7444 };
    for (const [dy, r] of [
      [0.066, 0.05],
      [-0.06, 0.036],
    ] as const)
      builder.add(new CylinderGeometry(r * 0.6, r, 0.022, 8), { ...brass, at: [x, y + dy, z] });
    builder.add(new SphereGeometry(0.012, 8, 6), { ...brass, at: [x, y + 0.086, z] });
    builder.add(softBox(0.014, 0.014, 0.13, 0.003, 0.2), {
      ...brass,
      at: [x - Math.sin(yaw) * 0.07, y + 0.09, z - Math.cos(yaw) * 0.07],
      turn: [0, yaw, 0],
    });
  }
}

export function hallStatics() {
  const builder = new Builder();
  floor(builder, 2.45, -2.75, BACK + 0.05, 17);
  ceiling(builder, 2.45, -2.75, BACK + 0.05);
  walls(builder);
  runner(builder);
  coats(builder);
  lanterns(builder);
  lampStand(builder, HALL_LAMP[0], HALL_LAMP[2], HALL_LAMP[1]);
  roundWindow(builder, [...HALL_WINDOW.at], HALL_WINDOW.radius);
  for (let i = 0; i < DOORS; i++) {
    doorFrame(builder, doorSpot(i));
    doorLeaf(builder, doorSpot(i), DOOR_FELTS[i]!, `leaf${i}`);
    wreath(builder, doorSpot(i), `wreath${i}`);
  }
  return builder.finish();
}

/** Building blocks the hall and the library share: floor boards, beams, a lamp, a window frame. */
import { CylinderGeometry, TorusGeometry } from "three";
import type { Builder, Look } from "../room/builder";
import { graded, lathe, seeded, softBox, surface } from "../room/geometry";
import { CEILING } from "../room/layout";

export const BEAM = 0x54382a;
export const WALNUT = 0x8a5c3d;

/** Honey floorboards along z over a rectangle. */
export function floor(
  builder: Builder,
  halfWidth: number,
  from: number,
  to: number,
  seed: number,
): void {
  const random = seeded(seed);
  const boards = [0xa87445, 0x96663c, 0xb4834f, 0x9d6d42, 0xa9794a];
  for (let x = -halfWidth; x < halfWidth; ) {
    const width = 0.17 + random() * 0.07;
    let z = from - random() * 0.8;
    while (z < to) {
      const length = 1.1 + random() * 1.3;
      const near = Math.max(z, from);
      const far = Math.min(z + length, to);
      z += length;
      if (far - near < 0.05) continue;
      const vs = graded([0, far - near], 3, 0.007);
      const left = x;
      const board = surface([0, 0.007, width - 0.007, width], vs, (u, v, position, normal) => {
        const edge = u === 0 || u === width || v === 0 || v === far - near;
        position.set(left + u, edge ? -0.004 : 0, far - v);
        normal.set(0, 1, 0);
      });
      builder.add(board, {
        color: boards[Math.floor(random() * boards.length)]!,
        texture: "wood",
        grainTurn: true,
        lit: 0.018,
        chart: "floor",
        shade: (p) => (p.y < -0.001 ? 0.45 : 1),
      });
    }
    x += width;
  }
}

export function ceiling(builder: Builder, halfWidth: number, from: number, to: number): void {
  const plane = surface([-halfWidth, halfWidth], [from, to], (x, z, position, normal) => {
    position.set(x, CEILING, z);
    normal.set(0, -1, 0);
  });
  builder.add(plane, { color: 0x8c7a74, texture: "plaster", lit: 0.05 });
}

/** A timber running from left to right, `turn` radians about y. */
export function timber(
  builder: Builder,
  size: [number, number, number],
  at: [number, number, number],
  turn = 0,
  color = BEAM,
): void {
  builder.add(softBox(...size, 0.02, 0.16), {
    color,
    texture: "wood",
    at,
    turn: [0, turn, 0],
  });
}

/** A standing lamp; its paper shade glows at runtime, at `height`. */
export function lampStand(builder: Builder, x: number, z: number, height: number): void {
  const brass: Look = { color: 0x9a7444 };
  builder.add(
    lathe(
      [
        [0, 0],
        [0.15, 0],
        [0.14, 0.022],
        [0.03, 0.04],
        [0, 0.045],
      ],
      24,
    ),
    { ...brass, at: [x, 0, z] },
  );
  builder.add(new CylinderGeometry(0.012, 0.014, height - 0.08, 10, 6), {
    ...brass,
    at: [x, (height - 0.08) / 2 + 0.03, z],
  });
}

/** A round wooden window frame with a cross of thin bars, facing +z. */
export function roundWindow(
  builder: Builder,
  at: [number, number, number],
  radius: number,
  yaw = 0,
): void {
  const look: Look = { color: 0x6e4a35, texture: "wood", at, turn: [0, yaw, 0] };
  builder.add(new TorusGeometry(radius + 0.015, 0.033, 10, 48).translate(0, 0, 0.03), look);
  for (const [w, h] of [
    [radius * 2, 0.016],
    [0.016, radius * 2],
  ] as const)
    builder.add(
      softBox(w, h, 0.016, 0.004, 0.2).map((part) => part.translate(0, 0, 0.022)),
      look,
    );
}

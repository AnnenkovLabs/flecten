/** The still parts of the holiday: the tree's trunk and tub, presents, the cat's pouf. Baked. */
import { ConeGeometry, CylinderGeometry, TorusGeometry } from "three";
import type { Builder } from "./builder";
import { lathe, softBox } from "./geometry";
import { CAT, TREE } from "./layout";

function trunk(builder: Builder): void {
  const at: [number, number, number] = [TREE.x, 0, TREE.z];
  // A woven tub with a rolled rim.
  builder.add(
    lathe(
      [
        [0, 0.004],
        [0.15, 0.004],
        [0.175, 0.03],
        [0.2, 0.22],
        [0.212, 0.235],
        [0.19, 0.25],
        [0.17, 0.235],
        [0, 0.21],
      ],
      28,
    ),
    {
      color: 0x9a6b45,
      texture: "wool",
      at,
      shade: (p) => 1 + 0.18 * Math.sin(p.y * 210) * Math.sin(Math.atan2(p.z, p.x) * 22),
    },
  );
  builder.add(new CylinderGeometry(0.035, 0.05, 0.32, 10, 2), {
    color: 0x4f3426,
    texture: "wood",
    at: [TREE.x, 0.34, TREE.z],
  });
  // Only for the bake: the crown's shadow on the floor and walls.
  builder.add(new ConeGeometry(TREE.radius * 0.7, TREE.height - 0.34, 12), {
    color: 0x2a3a2a,
    at: [TREE.x, 0.3 + (TREE.height - 0.34) / 2, TREE.z],
    ghost: true,
  });
}

/** Wrapped boxes with a crossed ribbon and a bow. */
function presents(builder: Builder): void {
  const gifts = [
    [-0.33, 0.23, 0.2, 0.15, 0.18, 0.35, 0xb8463c, 0xeadfca],
    [-0.08, 0.36, 0.16, 0.11, 0.16, -0.25, 0x7f6ab5, 0xe8a45c],
    [-0.47, -0.03, 0.14, 0.22, 0.14, 0.9, 0x5f8a62, 0xf0d9a8],
    [0.2, 0.34, 0.22, 0.09, 0.15, -0.6, 0xd9a15c, 0x9c3f4a],
  ] as const;
  for (const [dx, dz, w, h, d, yaw, paper, ribbon] of gifts) {
    const at: [number, number, number] = [TREE.x + dx, h / 2 + 0.002, TREE.z + dz];
    const turn: [number, number, number] = [0, yaw, 0];
    builder.add(softBox(w, h, d, 0.01, 0.07), { color: paper, at, turn });
    builder.add(softBox(0.022, h + 0.004, d + 0.004, 0.004, 1), { color: ribbon, at, turn });
    builder.add(softBox(w + 0.004, h + 0.003, 0.022, 0.004, 1), { color: ribbon, at, turn });
    for (const side of [-1, 1]) {
      builder.add(new TorusGeometry(0.024, 0.008, 5, 12).scale(1.35, 0.75, 1).rotateX(-1.25), {
        color: ribbon,
        at: [at[0] + Math.cos(yaw) * side * 0.028, h + 0.014, at[2] - Math.sin(yaw) * side * 0.028],
        turn: [0, yaw, side * 0.3],
      });
    }
  }
}

/** A felt bow crowns the tree, so no second star competes with the teammate. */
function topper(builder: Builder): void {
  const at = (dx: number, dy: number): [number, number, number] => [
    TREE.x + dx,
    TREE.height + dy,
    TREE.z + 0.02,
  ];
  const felt = { color: 0xc4564a, texture: "wool" } as const;
  for (const side of [-1, 1]) {
    builder.add(new TorusGeometry(0.052, 0.021, 7, 16).scale(1.25, 0.72, 0.6), {
      ...felt,
      at: at(side * 0.064, 0),
      turn: [0, 0, side * 0.35],
    });
    builder.add(softBox(0.034, 0.17, 0.008, 0.003, 1), {
      ...felt,
      at: at(side * 0.045, -0.095),
      turn: [0, 0, side * 0.4],
    });
  }
  builder.add(softBox(0.046, 0.042, 0.034, 0.014, 1), { ...felt, color: 0xa84339, at: at(0, 0) });
}

/** A knitted pouf beside the fire with a cushion on top, high enough to be seen from the chair. */
function pouf(builder: Builder): void {
  const at: [number, number, number] = [CAT.x, 0, CAT.z];
  const top = CAT.seat;
  builder.add(
    lathe(
      [
        [0, 0.004],
        [0.2, 0.004],
        [0.255, 0.04],
        [0.275, 0.12],
        [0.255, 0.2],
        [0.2, top - 0.06],
        [0, top - 0.06],
      ],
      30,
    ),
    {
      color: 0x5f8a80,
      texture: "wool",
      at,
      shade: (p) =>
        0.86 + 0.2 * Math.abs(Math.sin(Math.atan2(p.z, p.x) * 9 + Math.sin(p.y * 70) * 0.5)),
    },
  );
  builder.add(
    lathe(
      [
        [0, top - 0.07],
        [0.22, top - 0.065],
        [0.262, top - 0.035],
        [0.25, top - 0.004],
        [0.2, top + 0.008],
        [0.16, top - 0.008],
        [0, top - 0.012],
      ],
      30,
    ),
    {
      color: 0x7d6aa6,
      texture: "wool",
      at,
      shade: (p) => (Math.sin(Math.atan2(p.z, p.x) * 10) > 0.93 ? 0.8 : 1),
    },
  );
}

export function holiday(builder: Builder): void {
  trunk(builder);
  presents(builder);
  topper(builder);
  pouf(builder);
}

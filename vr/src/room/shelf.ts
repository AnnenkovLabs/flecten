import { PlaneGeometry } from "three";
import type { Builder, Look } from "./builder";
import { lathe, seeded, softBox } from "./geometry";
import { SHELF } from "./layout";
import { plant } from "./plant";

const COVERS = [
  0xb7a1e8, 0x86609a, 0xe8a45c, 0xc97b5a, 0x5d788a, 0xdccfbb, 0x9a525c, 0x6a8a6d, 0x45506e,
];
const YAW = Math.PI / 2;

/** Bookcase space: `du` runs along the left wall, away from the person; `inward` is off the wall. */
function place(du: number, y: number, inward = 0.19): [number, number, number] {
  return [SHELF.x + inward, y, SHELF.z - du];
}

/** Books with rubbed spine ends and a paper label, some leaning on their neighbours. */
function books(builder: Builder, level: number, from: number, to: number, seed: number): void {
  const random = seeded(seed);
  for (let u = from; u < to; ) {
    const w = 0.026 + random() * 0.032;
    const h = 0.19 + random() * 0.11;
    const d = 0.19 + random() * 0.05;
    const leaning = u + w * 2 > to;
    const lean = leaning ? 0.24 : (random() - 0.5) * 0.045;
    const color = COVERS[Math.floor(random() * COVERS.length)]!;
    const [x, , z] = place(u + w / 2 + (leaning ? 0.026 : 0), 0, 0.17 + random() * 0.03);
    const at: [number, number, number] = [
      x,
      level + (h / 2) * Math.cos(lean) + (w / 2) * Math.abs(Math.sin(lean)),
      z,
    ];
    const turn: [number, number, number] = [0, YAW + (random() - 0.5) * 0.05, lean];
    builder.add(softBox(w, h, d, 0.007, 2), {
      color,
      at,
      turn,
      shade: (p) =>
        p.z > d / 2 - 0.009 && Math.abs(p.y) > h / 2 - 0.02
          ? 1.45
          : 0.94 + 0.08 * Math.sin(p.y * 41 + p.x * 90),
    });
    const label = 0.04 + random() * 0.07;
    for (const dy of random() > 0.45 ? [label] : [label, label - 0.018]) {
      const band = new PlaneGeometry(w * 0.8, 0.007).translate(0, dy, d / 2 + 0.0008);
      builder.add(band, { color: random() > 0.5 ? 0xe9d7a8 : 0xc9a15c, at, turn });
    }
    u += w + 0.003;
  }
}

export function shelf(builder: Builder): void {
  const wood: Look = { color: 0x8a5c3d, texture: "wood" };
  const { width, top } = SHELF;
  const turn: [number, number, number] = [0, YAW, 0];
  for (const y of [0.09, 0.45])
    builder.add(softBox(width, 0.035, 0.31, 0.012, 2), {
      ...wood,
      at: place(0, y),
      turn,
      lit: 0.01,
    });
  builder.add(softBox(width + 0.06, 0.045, 0.34, 0.018, 2), {
    ...wood,
    at: place(0, top - 0.022),
    turn,
    lit: 0.01,
  });
  for (const side of [-1, 0.1, 1]) {
    builder.add(softBox(0.04, top - 0.03, 0.3, 0.014, 2), {
      ...wood,
      at: place((side * (width - 0.04)) / 2, (top - 0.03) / 2),
      turn,
      lit: 0.013,
    });
  }
  builder.add(softBox(width, top - 0.05, 0.012, 0.003, 2), {
    ...wood,
    color: 0x54372a,
    at: place(0, top / 2, 0.04),
    turn,
    lit: 0.018,
  });

  books(builder, 0.108, -0.69, -0.16, 19);
  books(builder, 0.108, 0.1, 0.36, 5);
  books(builder, 0.468, -0.33, 0.03, 8);
  books(builder, 0.468, 0.11, 0.67, 27);
  // A wicker basket, a little stack lying flat and a box rest the eye between the rows.
  const wicker = (color: number, at: [number, number, number], scale: number): void =>
    builder.add(
      lathe(
        [
          [0, 0],
          [0.11, 0],
          [0.135, 0.09],
          [0.132, 0.19],
          [0.146, 0.2],
          [0.118, 0.202],
          [0.105, 0.17],
        ].map(([r, y]) => [r! * scale, y! * scale] as const),
        30,
      ),
      {
        color,
        texture: "wool",
        at,
        shade: (p) => 1 + 0.16 * Math.sin((p.y * 260) / scale),
      },
    );
  wicker(0xc29c6a, place(-0.52, 0.468), 1);
  for (const [i, color] of [0x5d788a, 0xdccfbb, 0x9a525c].entries()) {
    builder.add(softBox(0.22 - i * 0.02, 0.032, 0.18, 0.006, 2), {
      color,
      at: place(0.53, 0.126 + i * 0.033),
      turn: [0, YAW + (i - 1) * 0.11, 0],
    });
  }

  plant(builder, place(-0.67, top), 0.4, 11);
  builder.add(softBox(0.15, 0.06, 0.13, 0.014, 2), {
    color: 0x9c5f4c,
    at: place(0.62, top + 0.03),
    turn: [0, YAW + 0.25, 0],
  });
  builder.add(
    lathe(
      [
        [0, 0],
        [0.03, 0],
        [0.058, 0.045],
        [0.048, 0.092],
        [0.018, 0.125],
        [0.025, 0.15],
        [0.018, 0.15],
      ],
      32,
    ),
    {
      color: 0x739693,
      at: place(0.62, top + 0.06, 0.2),
    },
  );
}

import {
  BufferAttribute,
  type BufferGeometry,
  CircleGeometry,
  CylinderGeometry,
  Path,
  Shape,
  ShapeGeometry,
  TorusGeometry,
  Vector2,
  Vector3,
} from "three";
import type { Builder, Look } from "./builder";
import { lathe, seeded, softBox, steps, surface } from "./geometry";
import { LAPTOP, MUG, SEAT, SEAT_HEIGHT, TABLE } from "./layout";

const OAK = 0xa8744e;
/** The top is calmer than the rest: the fire and the teammate are what the eye should find. */
const HONEY = 0x8c6344;
const TOP = TABLE.y;
const POWER = 2.7;

/** [inset from the rim, height below the top face, normal outward, normal up] */
type Ring = [number, number, number, number];

function ringSurface(profile: Ring[], angles: number[]): BufferGeometry {
  const { halfW, halfD } = TABLE;
  const curve = (c: number): number => Math.sign(c) * Math.abs(c) ** (2 / POWER);
  const n = new Vector3();
  return surface(
    profile.map((_, i) => i),
    angles,
    (i, angle, position, normal) => {
      const [inset, down, out, up] = profile[i]!;
      const cx = curve(Math.cos(angle));
      const cz = curve(Math.sin(angle));
      // Years of elbows: the rim is not quite true.
      const worn = 1 + 0.0035 * Math.sin(angle * 5 + 0.7) + 0.002 * Math.sin(angle * 11);
      position.set(cx * (halfW - inset) * worn, -down, -cz * (halfD - inset) * worn);
      n.set(cx / halfW, 0, -cz / halfD)
        .normalize()
        .multiplyScalar(out);
      normal.set(n.x, up, n.z).normalize();
    },
  );
}

/** A thick oval top with generously rounded edges: the flat face, then the rim unrolled. */
function tableTop(): [top: BufferGeometry, rim: BufferGeometry] {
  const { halfD, thick } = TABLE;
  const bevel = 0.026;
  const face: Ring[] = [
    [halfD, 0, 0, 1],
    [halfD * 0.6, 0, 0, 1],
    [0.07, 0, 0, 1],
  ];
  for (let i = 0; i <= 3; i++) {
    const a = (i / 3) * (Math.PI / 4);
    face.push([bevel * (1 - Math.sin(a)), bevel * (1 - Math.cos(a)), Math.sin(a), Math.cos(a)]);
  }
  const rim: Ring[] = [];
  for (let i = 3; i <= 6; i++) {
    const a = (i / 6) * (Math.PI / 2);
    rim.push([bevel * (1 - Math.sin(a)), bevel * (1 - Math.cos(a)), Math.sin(a), Math.cos(a)]);
  }
  for (let i = 0; i <= 4; i++) {
    const a = (i / 4) * (Math.PI / 2);
    rim.push([
      bevel * (1 - Math.cos(a)),
      thick - bevel + bevel * Math.sin(a),
      Math.cos(a),
      -Math.sin(a),
    ]);
  }
  rim.push([0.1, thick, 0, -1], [halfD, thick, 0, -1]);
  const angles = steps(0, Math.PI * 2, Math.PI / 64);
  const side = ringSurface(rim, angles);
  const chart = new Float32Array(angles.length * rim.length * 2);
  angles.forEach((angle, j) => {
    rim.forEach((_, i) => {
      chart.set([angle * 0.6, Math.min(i, 9) * 0.011], (j * rim.length + i) * 2);
    });
  });
  side.setAttribute("chart", new BufferAttribute(chart, 2));
  return [ringSurface(face, angles), side];
}

function furniture(builder: Builder): void {
  const { x, z, y, thick } = TABLE;
  const look: Look = { color: OAK, texture: "wood", group: "table" };
  const [top, rim] = tableTop();
  // The top has one long grain of its own, worn pale at the rim.
  builder.add(top, {
    ...look,
    color: HONEY,
    texture: "top",
    at: [x, y, z],
    lit: 0.0042,
    surface: "oiled",
    // A pool of lamplight in the middle, falling into dusk towards the edge.
    shade: (p) =>
      1.06 -
      0.44 *
        Math.min(1, Math.max(0, Math.hypot(p.x / TABLE.halfW, p.z / TABLE.halfD) - 0.2) / 0.82),
  });
  builder.add(rim, {
    ...look,
    color: HONEY,
    at: [x, y, z],
    lit: 0.008,
    shade: (p) => (p.y > -0.02 ? 0.96 : 0.82),
  });
  const height = y - thick;
  for (const [sx, sz] of [
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
  ] as const) {
    builder.add(
      lathe(
        [
          [0, 0],
          [0.021, 0],
          [0.026, 0.03],
          [0.022, 0.06],
          [0.036, height - 0.09],
          [0.04, height],
        ],
        20,
      ),
      {
        ...look,
        color: 0x8f5f3a,
        at: [x + sx * 0.57, 0, z + sz * 0.27],
        turn: [-sz * 0.04, 0, sx * 0.04],
      },
    );
  }
  for (const sz of [-1, 1])
    builder.add(softBox(1.16, 0.06, 0.035, 0.012, 0.4), {
      ...look,
      at: [x, height - 0.03, z + sz * 0.26],
    });
}

function mug(builder: Builder): void {
  const table: Look = { color: 0x8d74c4, group: "table" };
  // Knitted coaster: rings of braid under the mug.
  for (let i = 0; i < 4; i++) {
    builder.add(
      new TorusGeometry(0.014 + i * 0.015, 0.0062, 6, 32).rotateX(Math.PI / 2).scale(1, 0.55, 1),
      {
        ...table,
        texture: "wool",
        color: i % 2 ? 0xd6c6ae : 0xbd8458,
        at: [MUG.x, TOP + 0.0045, MUG.z],
      },
    );
  }
  const y = TOP + 0.006;
  builder.add(
    lathe(
      [
        [0, 0],
        [0.033, 0],
        [0.042, 0.006],
        [0.0455, 0.03],
        [0.044, 0.094],
        [0.0425, 0.099],
        [0.04, 0.0995],
        [0.0385, 0.095],
        [0.0375, 0.02],
        [0, 0.018],
      ],
      48,
    ),
    {
      ...table,
      at: [MUG.x, y, MUG.z],
      shade: (p) => (p.y > 0.092 ? 1.35 : p.y < 0.03 ? 0.7 : 1),
    },
  );
  builder.add(new TorusGeometry(0.027, 0.0082, 10, 28, Math.PI * 1.25), {
    ...table,
    at: [MUG.x + 0.043, y + 0.05, MUG.z + 0.004],
    turn: [0, -0.3, -Math.PI * 0.625],
  });
  builder.add(new CircleGeometry(0.038, 32).rotateX(-Math.PI / 2), {
    ...table,
    color: 0x4a2a18,
    at: [MUG.x, y + 0.083, MUG.z],
  });
}

/** A small clay pot with a sprig of dried flowers. */
function pot(builder: Builder): void {
  const at: [number, number, number] = [-0.45, TOP, -1.03];
  builder.add(
    lathe(
      [
        [0, 0],
        [0.028, 0],
        [0.046, 0.018],
        [0.05, 0.04],
        [0.04, 0.062],
        [0.022, 0.074],
        [0.027, 0.084],
        [0.022, 0.086],
        [0.018, 0.078],
      ],
      40,
    ),
    {
      color: 0xc2785a,
      group: "table",
      at,
      shade: (p) => 1 + 0.07 * Math.sin(p.y * 520),
    },
  );
  const random = seeded(41);
  for (let i = 0; i < 7; i++) {
    const lean = (random() - 0.5) * 0.7;
    const around = random() * Math.PI * 2;
    const length = 0.07 + random() * 0.08;
    const turn: [number, number, number] = [Math.sin(around) * lean, 0, Math.cos(around) * lean];
    const tip = new Vector3(0, length, 0)
      .applyAxisAngle(new Vector3(0, 0, 1), turn[2])
      .applyAxisAngle(new Vector3(1, 0, 0), turn[0]);
    builder.add(new CylinderGeometry(0.0012, 0.0016, length, 4).translate(0, length / 2, 0), {
      color: 0x8a7a55,
      group: "table",
      at: [at[0], TOP + 0.075, at[2]],
      turn,
    });
    builder.add(new CircleGeometry(0.008, 7).rotateX(-0.6), {
      color: i % 3 ? 0xe6d3a3 : 0xb7a1e8,
      group: "table",
      at: [at[0] + tip.x, TOP + 0.075 + tip.y, at[2] + tip.z + 0.001],
    });
  }
}

/** The teammate's laptop: its lid's back is towards the person, with a little star sticker. */
function laptop(builder: Builder): void {
  const c = Math.cos(LAPTOP.yaw);
  const s = Math.sin(LAPTOP.yaw);
  const place = (dx: number, dy: number, dz: number): [number, number, number] => [
    LAPTOP.x + dx * c + dz * s,
    TOP + dy,
    LAPTOP.z - dx * s + dz * c,
  ];
  const look: Look = { color: 0x8f8aa6, group: "table" };
  builder.add(softBox(0.25, 0.012, 0.15, 0.005, 0.1), {
    ...look,
    at: place(0, 0.006, 0),
    turn: [0, LAPTOP.yaw, 0],
  });
  builder.add(softBox(0.2, 0.002, 0.08, 0.001, 0.1), {
    ...look,
    color: 0x3d3950,
    at: place(0, 0.0125, -0.012),
    turn: [0, LAPTOP.yaw, 0],
  });
  const lean = 0.24;
  const lid = softBox(0.25, 0.145, 0.008, 0.004, 0.1);
  for (const face of lid) face.translate(0, 0.0725, 0).rotateX(lean);
  builder.add(lid, {
    ...look,
    color: 0x9d97b6,
    at: place(0, 0.01, 0.07),
    turn: [0, LAPTOP.yaw, 0],
  });
  const star = new Shape();
  for (let i = 0; i <= 10; i++) {
    const a = Math.PI / 2 + (i * Math.PI) / 5;
    const r = i % 2 ? 0.012 : 0.024;
    const point = new Vector2(Math.cos(a) * r, Math.sin(a) * r);
    if (i === 0) star.moveTo(point.x, point.y);
    else star.lineTo(point.x, point.y);
  }
  star.holes.push(new Path().absarc(0, 0, 0.004, 0, Math.PI * 2, true));
  const sticker = new ShapeGeometry(star).translate(0.02, 0.078, 0.0048).rotateX(lean);
  builder.add(sticker, {
    ...look,
    color: 0xf6c64a,
    at: place(0, 0.01, 0.07),
    turn: [0, LAPTOP.yaw, 0],
  });
}

/** Cushioned three-legged stool; the cushion's top is the seat height. */
function stool(builder: Builder): void {
  const wood: Look = { color: 0x8f5f3a, texture: "wood", group: "side" };
  const { x, z } = SEAT;
  const seat = SEAT_HEIGHT - 0.062;
  builder.add(
    lathe(
      [
        [0, -0.036],
        [0.17, -0.036],
        [0.19, -0.024],
        [0.192, -0.006],
        [0.175, 0.006],
        [0, 0.006],
      ],
      48,
    ),
    { ...wood, at: [x, seat, z] },
  );
  builder.add(
    lathe(
      [
        [0.155, 0],
        [0.186, 0.012],
        [0.19, 0.03],
        [0.178, 0.048],
        [0.14, 0.061],
        [0.08, 0.064],
        [0.02, 0.06],
        [0, 0.058],
      ],
      48,
    ),
    {
      color: 0x8468ad,
      texture: "wool",
      group: "side",
      at: [x, seat, z],
    },
  );
  for (let i = 0; i < 3; i++) {
    const angle = -Math.PI / 2 + (i * Math.PI * 2) / 3;
    builder.add(new CylinderGeometry(0.02, 0.015, seat, 12, 6), {
      ...wood,
      at: [x + Math.cos(angle) * 0.135, seat / 2 - 0.018, z + Math.sin(angle) * 0.135],
      turn: [-Math.sin(angle) * 0.07, 0, Math.cos(angle) * 0.07],
    });
  }
  builder.add(new TorusGeometry(0.132, 0.008, 6, 36).rotateX(Math.PI / 2), {
    ...wood,
    at: [x, 0.3, z],
  });
}

export function table(builder: Builder): void {
  furniture(builder);
  mug(builder);
  pot(builder);
  laptop(builder);
  stool(builder);
}

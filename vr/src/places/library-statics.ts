/** The round-ended library. The person is at the origin and faces -z. */
import { PlaneGeometry } from "three";
import { Builder, type Look } from "../room/builder";
import { type DoorAt, doorFrame, doorLeaf } from "../room/door";
import { lathe, seeded, softBox, surface } from "../room/geometry";
import { wall } from "../room/shell";
import { BEAM, ceiling, floor, lampStand, roundWindow, timber, WALNUT } from "./parts";
import type { PointLight } from "./statics";

const DEG = Math.PI / 180;
/** The bookcase: where the books stand from the person, and the heights of the boards under them. */
export const SHELVES = {
  books: 1.22,
  front: 1.185,
  back: 1.37,
  /** Boards of the three rows a hand reaches, top row first. */
  rows: [1.335, 1.045, 0.755],
} as const;
export const COLUMNS = 6;
export const COLUMN_STEP = 15 * DEG;
export const BOOK = { width: 0.17, height: 0.23, depth: 0.035 } as const;

/** A book standing on the shelf: its middle, and the yaw that turns its cover to the person. */
export function bookSpot(index: number): { x: number; y: number; z: number; yaw: number } {
  const column = index % COLUMNS;
  const row = Math.floor(index / COLUMNS);
  const angle = (column - (COLUMNS - 1) / 2) * COLUMN_STEP;
  return {
    x: Math.sin(angle) * SHELVES.books,
    y: SHELVES.rows[row]! + BOOK.height / 2 + 0.001,
    z: -Math.cos(angle) * SHELVES.books,
    yaw: -angle,
  };
}

/** The tag of a row: on the edge of its board, at the left end but clear of the ladder. */
export function labelSpot(row: number): { x: number; y: number; z: number; yaw: number } {
  const angle = -35 * DEG;
  const radius = SHELVES.front - 0.008;
  return {
    x: Math.sin(angle) * radius,
    y: SHELVES.rows[row]! - 0.02,
    z: -Math.cos(angle) * radius,
    yaw: -angle,
  };
}

const polar = (radius: number, angle: number): [number, number] => [
  Math.sin(angle) * radius,
  -Math.cos(angle) * radius,
];
const WALL = 1.42;
const APSE = [-62, -31, 0, 31, 62].map((d) => polar(WALL / Math.cos(15.5 * DEG), d * DEG));
const SIDE = 1.64;
const BACK = 1.2;

/** The door back to the hall, on the right. */
export const LIBRARY_DOOR: DoorAt = (() => {
  const [ax, az] = APSE[APSE.length - 1]!;
  const bx = SIDE;
  const bz = 0.35;
  return { x: (ax + bx) / 2, z: (az + bz) / 2, yaw: Math.atan2(az - bz, bx - ax) };
})();
export const LIBRARY_LAMP = [-1.22, 1.42, 0.12] as const;
export const LIBRARY_WINDOW = (() => {
  const [ax, az] = APSE[0]!;
  const x = (ax - SIDE) / 2;
  const z = (az + 0.35) / 2;
  const yaw = Math.atan2(0.35 - az, SIDE + ax);
  return {
    at: [x + Math.sin(yaw) * 0.012, 1.62, z + Math.cos(yaw) * 0.012] as const,
    radius: 0.17,
    yaw,
  };
})();
export const TABLE = { x: 0, y: 0.8, z: -0.4, radius: 0.26 } as const;
/** Where the blank book lies: propped up, its cover towards the person's eyes. */
export const BLANK_REST = { position: [0, 0.895, -0.38], tilt: -1.14 } as const;
export const BLANK_DEPTH = 0.052;

export const LIBRARY_LIGHTS: readonly PointLight[] = [
  {
    at: [...LIBRARY_LAMP],
    color: [0.62, 0.4, 0.22],
    layer: 0,
    floor: 0.1,
    radius: 0.11,
    rays: 10,
  },
  // A lantern high over the middle of the floor, and the light of the landing behind.
  { at: [0, 2.45, -0.35], color: [0.62, 0.43, 0.3], layer: 0, floor: 0.45, radius: 0.2, rays: 10 },
  { at: [0.3, 1.9, 0.7], color: [0.34, 0.24, 0.2], layer: 0, floor: 0.5, radius: 0.3, rays: 6 },
  {
    at: [-1.35, 1.62, -0.14],
    color: [0.07, 0.11, 0.3],
    layer: 0,
    floor: 0.1,
    radius: 0.12,
    rays: 4,
  },
];

const COVERS = [0x86609a, 0xc97b5a, 0x5d788a, 0x9a525c, 0x6a8a6d, 0x45506e, 0x8a6a46, 0x7a4a5e];

/** Old books seen from their spines, along an arc of one shelf. */
function spines(
  builder: Builder,
  level: number,
  from: number,
  to: number,
  tall: number,
  seed: number,
): void {
  const random = seeded(seed);
  for (let angle = from; angle < to; ) {
    const w = 0.028 + random() * 0.03;
    const h = tall * (0.7 + random() * 0.3);
    const step = w / 1.215;
    if (angle + step > to) break;
    const middle = angle + step / 2;
    angle += step + 0.0025;
    const [x, z] = polar(1.285 + random() * 0.025, middle);
    const at: [number, number, number] = [x, level + h / 2, z];
    const turn: [number, number, number] = [0, -middle, (random() - 0.5) * 0.05];
    builder.add(softBox(w - 0.002, h, 0.12, 0.006, 2), {
      color: COVERS[Math.floor(random() * COVERS.length)]!,
      at,
      turn,
    });
    builder.add(
      new PlaneGeometry(w * 0.75, 0.008).translate(0, h * (random() * 0.5 - 0.1), 0.0612),
      {
        color: random() > 0.5 ? 0xe9d7a8 : 0xc9a15c,
        at,
        turn,
      },
    );
  }
}

function bookcase(builder: Builder): void {
  const wood: Look = { color: WALNUT, texture: "wood" };
  const levels = [0.11, 0.44, ...SHELVES.rows, 1.86, 2.19];
  const piece = 15 * DEG;
  for (let k = 0; k < 8; k++) {
    const angle = (k - 3.5) * piece;
    const at = (radius: number, y: number): [number, number, number] => {
      const [x, z] = polar(radius, angle);
      return [x, y, z];
    };
    const width = (radius: number): number => 2 * radius * Math.tan(piece / 2) + 0.004;
    const turn: [number, number, number] = [0, -angle, 0];
    for (const y of levels) {
      builder.add(softBox(width(1.3), 0.024, 0.18, 0.006, 0.12), {
        ...wood,
        at: at(1.28, y - 0.012),
        turn,
      });
      builder.add(softBox(width(1.19), 0.02, 0.012, 0.004, 0.12), {
        ...wood,
        at: at(SHELVES.front + 0.006, y + 0.002),
        turn,
      });
    }
    builder.add(softBox(width(1.37), 2.3, 0.012, 0.004, 0.2), {
      ...wood,
      color: 0x54372a,
      at: at(1.372, 1.17),
      turn,
    });
    builder.add(softBox(width(1.24), 0.09, 0.24, 0.018, 0.12), {
      ...wood,
      at: at(1.27, 2.34),
      turn,
    });
  }
  for (const angle of [-60, 60]) {
    const [x, z] = polar(1.275, angle * DEG);
    builder.add(softBox(0.05, 2.32, 0.21, 0.016, 0.16), {
      ...wood,
      grainTurn: true,
      at: [x, 1.17, z],
      turn: [0, -angle * DEG, 0],
    });
  }
  const full = 58.5 * DEG;
  spines(builder, 0.11, -full, full, 0.29, 3);
  spines(builder, 0.44, -full, full, 0.27, 11);
  spines(builder, 1.86, -full, full, 0.29, 23);
  spines(builder, 2.19, -full, full, 0.12, 31);
  SHELVES.rows.forEach((level, i) => {
    spines(builder, level, -full, -45 * DEG, 0.25, 41 + i);
    spines(builder, level, 45 * DEG, full, 0.25, 51 + i);
  });
}

/** A small round table with a sloped rest for the blank book. */
function readingTable(builder: Builder): void {
  const { x, y, z, radius } = TABLE;
  const wood: Look = { color: 0x9a6a45, texture: "wood", at: [x, 0, z] };
  builder.add(
    lathe(
      [
        [0, y - 0.035],
        [radius - 0.02, y - 0.035],
        [radius, y - 0.016],
        [radius - 0.006, y],
        [0, y],
      ],
      40,
    ),
    { ...wood, texture: "top" },
  );
  builder.add(
    lathe(
      [
        [0.16, 0.012],
        [0.15, 0.035],
        [0.04, 0.07],
        [0.026, 0.3],
        [0.04, 0.45],
        [0.024, 0.6],
        [0.045, y - 0.035],
      ],
      20,
    ),
    wood,
  );
  // The sloped rest the blank book leans on, and the ledge that stops it.
  const { position, tilt } = BLANK_REST;
  const out = [0, Math.sin(-tilt), Math.cos(tilt)] as const;
  const up = [0, Math.cos(tilt), Math.sin(tilt)] as const;
  const off = (n: number, u: number): [number, number, number] => [
    0,
    position[1] + out[1] * n + up[1] * u,
    position[2] + out[2] * n + up[2] * u,
  ];
  builder.add(softBox(0.19, 0.19, 0.014, 0.004, 0.1), {
    ...wood,
    at: off(-0.038, -0.02),
    turn: [tilt, 0, 0],
  });
  builder.add(softBox(0.19, 0.012, 0.07, 0.004, 0.1), {
    ...wood,
    at: off(-0.004, -0.122),
    turn: [tilt, 0, 0],
  });
}

function rug(builder: Builder): void {
  const bands = [0x6a4f72, 0x8a7287, 0xc4b198, 0x8a7287, 0xa8705a, 0x6a4f72, 0xc4b198, 0x8a7287];
  const width = 0.115;
  const around = Array.from({ length: 49 }, (_, i) => (i / 48) * Math.PI * 2);
  bands.forEach((color, i) => {
    const ring = surface(around, [i * width, (i + 1) * width], (angle, r, position, normal) => {
      position.set(Math.cos(angle) * r, 0.01, -0.38 + Math.sin(angle) * r);
      normal.set(0, 1, 0);
    });
    builder.add(ring, { color, texture: "wool", lit: 0.02 });
  });
}

function ladder(builder: Builder): void {
  const angle = -54 * DEG;
  const lean = 0.2;
  const wood: Look = { color: 0xa8703f, texture: "wood", grainTurn: true };
  const [x, z] = polar(1.06, angle);
  const place = (dx: number, y: number): [number, number, number] => {
    const out = -(y - 1) * Math.tan(lean);
    return [
      x + Math.cos(angle) * dx - Math.sin(angle) * out,
      y,
      z + Math.sin(angle) * dx + Math.cos(angle) * out,
    ];
  };
  for (const side of [-0.14, 0.14])
    builder.add(softBox(0.034, 2.05, 0.028, 0.01, 0.2), {
      ...wood,
      at: place(side, 1.02),
      turn: [-lean, -angle, 0],
    });
  for (let y = 0.22; y < 1.9; y += 0.27)
    timber(builder, [0.28, 0.028, 0.045], place(0, y), -angle, 0x8a5c3d);
}

export function libraryStatics() {
  const builder = new Builder();
  floor(builder, 1.7, -1.6, BACK + 0.05, 29);
  ceiling(builder, 1.7, -1.6, BACK + 0.05);
  const left = APSE[0]!;
  const right = APSE[APSE.length - 1]!;
  wall(builder, [-SIDE, BACK], [-SIDE, 0.35], 0x7d607a);
  wall(builder, [-SIDE, 0.35], left, 0x86667f);
  for (let i = 0; i < APSE.length - 1; i++) wall(builder, APSE[i]!, APSE[i + 1]!, 0x86667f);
  wall(builder, right, [SIDE, 0.35], 0x86667f);
  wall(builder, [SIDE, 0.35], [SIDE, BACK], 0x7d607a);
  wall(builder, [SIDE, BACK], [-SIDE, BACK], 0x76596f);
  for (const z of [-0.62, 0.62]) timber(builder, [3.3, 0.12, 0.14], [0, 2.74, z], 0, BEAM);
  bookcase(builder);
  readingTable(builder);
  rug(builder);
  ladder(builder);
  lampStand(builder, LIBRARY_LAMP[0], LIBRARY_LAMP[2], LIBRARY_LAMP[1]);
  roundWindow(builder, [...LIBRARY_WINDOW.at], LIBRARY_WINDOW.radius, LIBRARY_WINDOW.yaw);
  doorFrame(builder, LIBRARY_DOOR);
  doorLeaf(builder, LIBRARY_DOOR, 0xe8a45c, "leaf0");
  return builder.finish();
}

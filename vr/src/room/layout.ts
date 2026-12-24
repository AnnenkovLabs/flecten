// Metres. The user sits at the origin facing -z. Shared by the runtime and the offline bake.
export const CEILING = 2.8;

/** Floor corners, deliberately not square: [x, z]. */
export const CORNER = {
  farLeft: [-2.38, -3.34],
  farRight: [2.58, -3.22],
  nearRight: [2.46, 1.22],
  nearLeft: [-2.5, 1.14],
} as const;

/** Window in the far wall; u runs along that wall from the far left corner. */
export const WINDOW = { u0: 2.2, u1: 4.06, y0: 0.8, y1: 2.34, depth: 0.2 } as const;

const wallX = CORNER.farRight[0] - CORNER.farLeft[0];
const wallZ = CORNER.farRight[1] - CORNER.farLeft[1];
export const FAR_LENGTH = Math.hypot(wallX, wallZ);
/** Yaw of the far wall, so things hung on it lie flat. */
export const FAR_YAW = -Math.atan2(wallZ, wallX);
/** World point on the far wall at distance u, pushed `inward` metres into the room. */
export function onFarWall(u: number, inward = 0): [x: number, z: number] {
  const dx = wallX / FAR_LENGTH;
  const dz = wallZ / FAR_LENGTH;
  return [CORNER.farLeft[0] + dx * u - dz * inward, CORNER.farLeft[1] + dz * u + dx * inward];
}

export const TABLE = { x: 0, z: -0.74, y: 0.72, halfW: 0.75, halfD: 0.425, thick: 0.055 } as const;
/** From the table edge to the eyes of the person: near enough to press every button by hand. */
export const SEAT_GAP = 0.42;
/** Where the seated person's head is, along z. */
export const CHAIR_Z = TABLE.z + TABLE.halfD + SEAT_GAP;
export const RUG = { x: 0.02, z: -0.92, radius: 1.18 } as const;
export const SEAT = { x: 0, z: -1.36 } as const;
/** Cushion top: the teammate's eyes sit near 1.05 m, over its laptop. */
export const SEAT_HEIGHT = 0.83;
export const LAMP = { x: 0.04, y: 1.81, z: -0.8, radius: 0.155 } as const;
export const LAPTOP = { x: 0.07, z: -1.075, yaw: -0.22 } as const;
/** At the back: the right third of the table belongs to the client's status board. */
export const MUG = { x: -0.22, z: -1.05 } as const;
export const BUTTON = { x: 0.27, y: TABLE.y + 0.028, z: -0.43 } as const;
export const CARD = { x: 0.08, z: -0.45 } as const;

/** The brick fireplace on the far wall: `u` is its middle, `depth` how far the chimney breast stands out. */
export const FIREPLACE = {
  u: 1.14,
  width: 1.5,
  depth: 0.32,
  open: 0.88,
  floor: 0.09,
  lintel: 0.76,
  mantel: 1.12,
} as const;
/** Fireplace space: x across the breast, `out` from the wall behind it. */
export function onHearth(dx: number, y: number, out: number): [x: number, y: number, z: number] {
  const [x, z] = onFarWall(FIREPLACE.u + dx, out);
  return [x, y, z];
}
/** Middle of the flames. */
export const FIRE = (() => {
  const [x, y, z] = onHearth(0, 0.34, 0.2);
  return { x, y, z };
})();
/** Candle flames on the mantel, as offsets across the breast. */
export const CANDLES = [
  [-0.64, FIREPLACE.mantel + 0.2],
  [-0.55, FIREPLACE.mantel + 0.145],
] as const;
/** The low bookcase along the left wall: `z` is its middle. */
export const SHELF = { x: -2.42, z: -1.45, width: 1.4, top: 0.84 } as const;
export const CLOCK = { u: FIREPLACE.u, y: 1.56, radius: 0.15 } as const;
export const TREE = { x: 2.0, z: -2.55, height: 1.74, radius: 0.52 } as const;
/** The door to the library: on the right wall towards the chair, seen by turning the head to the right. */
export const DOOR_AT = (() => {
  const [ax, az] = CORNER.farRight;
  const [bx, bz] = CORNER.nearRight;
  const z = -0.4;
  return { x: ax + ((z - az) / (bz - az)) * (bx - ax), z, yaw: Math.atan2(az - bz, bx - ax) };
})();
export const CAT = { x: -2.02, z: -2.6, yaw: 0.6, seat: 0.3 } as const;
export const GLOBE = { x: -0.66, z: -0.93 } as const;

/** While a scene is on the table the teammate sits by its end, so nothing hides its face. An offset. */
export const ASIDE = { x: -0.9, z: 0.18 } as const;

/** String bulbs around the window, as [u, y] on the far wall. */
export const BULBS: ReadonlyArray<readonly [number, number]> = (() => {
  const { u0, u1, y0, y1 } = WINDOW;
  const points: Array<[number, number]> = [];
  for (let i = 0; i <= 11; i++)
    points.push([u0 - 0.13 + Math.sin(i * 1.7) * 0.012, y0 + 0.12 + (i / 11) * (y1 - y0 - 0.02)]);
  for (let i = 1; i < 15; i++) {
    const t = i / 15;
    const sag = Math.abs(Math.sin(t * Math.PI * 3)) * 0.085;
    points.push([u0 - 0.13 + t * (u1 - u0 + 0.26), y1 + 0.17 - sag]);
  }
  for (let i = 11; i >= 2; i -= 1)
    points.push([u1 + 0.13 + Math.sin(i * 2.3) * 0.012, y0 + 0.12 + (i / 11) * (y1 - y0 - 0.02)]);
  return points;
})();

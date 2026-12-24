import { CanvasTexture, Mesh, MeshBasicMaterial, PlaneGeometry } from "three";
import type { Bundle } from "./bundle";
import type { Pose } from "./sim";
import { HANDLE, LEADERS, LOOP_POINTS, NECK, NECK_POINTS, SEGMENTS, TAIL_POINTS } from "./specs";
import { FIRST_TAIL, LOOP_STRAND, NECK_STRAND } from "./strands";
import type { World } from "./world";

/**
 * The whip laid down on the right of the table, in the table's own metres: +x right, +z to the person.
 * The handle lies free, the straps make two loops towards the middle and the tips fan out.
 * It stays clear of the state board (x 0.37) and of the play button by the near edge.
 */
const BUTT = { x: 0.642, y: 0.019, z: 0.27 };
const AXIS = { x: -0.05, z: -0.999 };
/** Centre of the patch the shadow covers. */
const MIDDLE = { x: 0.56, z: 0.13 };
/** Radius of the loops, and how far along the whip the tips leave them. */
const RING = 0.047;
const LEAVE = 0.43;
/** How far the second loop sits from the first. */
const DRIFT = { x: -0.018, z: 0.006 };
const PATCH = 0.5;

const ease = (k: number): number => {
  const t = Math.min(1, Math.max(0, k));
  return t * t * (3 - 2 * t);
};

/** The point `s` metres along the laid whip from the collar, `lane` -1 to 1 across the bundle. */
function along(s: number, lane: number): [number, number] {
  // Towards the middle of the table from the handle.
  const sideX = AXIS.z,
    sideZ = -AXIS.x;
  const turn = Math.min(s, LEAVE) / RING;
  const radius = RING + lane * 0.015 * ease((s - NECK) / 0.08);
  const cos = Math.cos(turn),
    sin = Math.sin(turn);
  const drift = ease(Math.min(s, LEAVE) / LEAVE);
  let x =
    BUTT.x +
    AXIS.x * HANDLE +
    sideX * (RING - radius * cos) +
    AXIS.x * radius * sin +
    DRIFT.x * drift;
  let z =
    BUTT.z +
    AXIS.z * HANDLE +
    sideZ * (RING - radius * cos) +
    AXIS.z * radius * sin +
    DRIFT.z * drift;
  if (s > LEAVE) {
    // Straight on off the loop, spreading as they go.
    const past = s - LEAVE;
    const spread = lane * 0.045 * (past / 0.12) ** 1.3;
    x += (AXIS.x * cos + sideX * sin) * past + (-sideX * cos + AXIS.x * sin) * spread;
    z += (AXIS.z * cos + sideZ * sin) * past + (-sideZ * cos + AXIS.z * sin) * spread;
  }
  return [x, z];
}

/** Lay the handle and every strap in their coil. `pose` receives where the handle is. */
export function layOut(bundle: Bundle, world: World, pose: Pose): void {
  const { top } = world;
  const { at, old, start, rest, touch } = bundle.strands;
  const place = (into: Float64Array, i: number, x: number, y: number, z: number): void => {
    into[i * 3] = top.x + x * top.cos + z * top.sin;
    into[i * 3 + 1] = top.y + y;
    into[i * 3 + 2] = top.z - x * top.sin + z * top.cos;
  };
  const put = (i: number, x: number, y: number, z: number): void => {
    place(at, i, x, y, z);
    place(old, i, x, y, z);
  };
  pose.x = top.x + BUTT.x * top.cos + BUTT.z * top.sin;
  pose.y = top.y + BUTT.y;
  pose.z = top.z - BUTT.x * top.sin + BUTT.z * top.cos;
  pose.ax = AXIS.x * top.cos + AXIS.z * top.sin;
  pose.ay = 0;
  pose.az = -AXIS.x * top.sin + AXIS.z * top.cos;
  pose.sx = -pose.az;
  pose.sy = 0;
  pose.sz = pose.ax;

  // The neck goes on from the collar and sinks to the table.
  const neck = start[NECK_STRAND]!;
  for (let i = 0; i < NECK_POINTS; i++) {
    const k = i / (NECK_POINTS - 1);
    const [x, z] = along(NECK * k, 0);
    put(neck + i, x, BUTT.y - 0.009 * k ** 2, z);
  }
  // The wrist loop lies in a drop shape beside the butt.
  const loop = start[LOOP_STRAND]!;
  for (let i = 0; i < LOOP_POINTS; i++) {
    const k = i / (LOOP_POINTS - 1);
    put(
      loop + i,
      BUTT.x + (k - 0.5) * 0.016 - Math.sin(Math.PI * k) * 0.07,
      0.005,
      BUTT.z + Math.sin(2 * Math.PI * k) * 0.022 - Math.sin(Math.PI * k) * 0.012,
    );
  }
  for (let l = 0; l < LEADERS; l++) {
    const first = start[FIRST_TAIL + l]!;
    for (let i = 0; i < TAIL_POINTS; i++) {
      const [x, z] = along(NECK + i * rest[first + 1]!, (l / (LEADERS - 1)) * 2 - 1);
      put(first + i, x, i === 0 ? 0.012 : 0.006, z);
    }
  }
  touch.fill(0);
  bundle.lay(pose, world);

  // What is seen is laid out strap by strap, side by side; the upper loop rests on the lower.
  const { echo } = bundle;
  bundle.tails.forEach((tail, t) => {
    const lane = ((t * 0.618034) % 1) * 2 - 1;
    for (let i = 0; i < TAIL_POINTS; i++) {
      const s = NECK + (i * tail.length) / SEGMENTS;
      const [x, z] = along(s, lane);
      const k = t * TAIL_POINTS + i;
      place(
        echo.at,
        k,
        x,
        i === 0 ? 0.012 : 0.0035 + (t % 6) * 0.0014 + ease((s - 0.2) / 0.22) * 0.006,
        z,
      );
      // They lie flat.
      echo.touch[k * 3] = echo.touch[k * 3 + 2] = 0;
      echo.touch[k * 3 + 1] = 1;
    }
  });
  bundle.arranged();
}

/** The soft contact shadow of the coil, drawn once from the laid points. */
export function createShadow(bundle: Bundle, world: World): Mesh {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 96;
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  const { top } = world;
  const px = (points: Float64Array, i: number): [number, number] => {
    const rx = points[i * 3]! - top.x,
      rz = points[i * 3 + 2]! - top.z;
    return [
      ((rx * top.cos - rz * top.sin - MIDDLE.x) / PATCH + 0.5) * 96,
      ((rx * top.sin + rz * top.cos - MIDDLE.z) / PATCH + 0.5) * 96,
    ];
  };
  const line = (
    points: Float64Array,
    first: number,
    count: number,
    width: number,
    alpha: number,
  ): void => {
    g.strokeStyle = `rgba(18,10,16,${alpha})`;
    g.lineWidth = width;
    g.lineCap = g.lineJoin = "round";
    g.beginPath();
    g.moveTo(...px(points, first));
    for (let i = first + 1; i < first + count; i++) g.lineTo(...px(points, i));
    g.stroke();
  };
  for (let t = 0; t < bundle.tails.length; t++) {
    line(bundle.echo.at, t * TAIL_POINTS, SEGMENTS + 1, 7, 0.035);
    line(bundle.echo.at, t * TAIL_POINTS, SEGMENTS + 1, 3, 0.07);
  }
  const { strands } = bundle;
  for (const width of [12, 9, 6]) {
    g.strokeStyle = "rgba(18,10,16,0.2)";
    line(strands.at, strands.start[NECK_STRAND]!, NECK_POINTS, width, 0.18);
    g.lineWidth = width + 2;
    g.beginPath();
    g.moveTo(((BUTT.x - MIDDLE.x) / PATCH + 0.5) * 96, ((BUTT.z - MIDDLE.z) / PATCH + 0.5) * 96);
    g.lineTo(
      ((BUTT.x + AXIS.x * HANDLE - MIDDLE.x) / PATCH + 0.5) * 96,
      ((BUTT.z + AXIS.z * HANDLE - MIDDLE.z) / PATCH + 0.5) * 96,
    );
    g.stroke();
  }
  const mesh = new Mesh(
    new PlaneGeometry(PATCH, PATCH).rotateX(-Math.PI / 2),
    new MeshBasicMaterial({ map: new CanvasTexture(canvas), transparent: true, depthWrite: false }),
  );
  placeShadow(mesh, world);
  return mesh;
}

export function placeShadow(mesh: Mesh, { top }: World): void {
  mesh.position.set(
    top.x + MIDDLE.x * top.cos + MIDDLE.z * top.sin,
    top.y + 0.0012,
    top.z - MIDDLE.x * top.sin + MIDDLE.z * top.cos,
  );
  mesh.rotation.y = Math.atan2(top.sin, top.cos);
}

/**
 * Paints the village beyond the window into public/town: `bun vr/scripts/town.ts`.
 * Path traced in workers, cut into layers by distance, lit things listed so the window can switch them.
 */
import { mkdir, writeFile } from "node:fs/promises";
import { availableParallelism } from "node:os";
import { Vector3 } from "three";
import { CELL, type Layer, type LightKind, type Manifest, type Place, type Point, type Stops, stops } from "../src/room/outside/projection";
import { height, POND_AT, pondLevel } from "./town-ground";
import { bloom, packMask, save, type Painted, tone } from "./town-image";
import { buildFigures, PIXELS } from "./town-figures";
import { at, PATHS, POND, ROAD } from "./town-plan";
import { buildVillage, layerAt } from "./town-scene";
import { type Job, STRIDE } from "./town-worker";

const out = new URL("../public/town/", import.meta.url).pathname;
const SAMPLES = Number(process.env.SAMPLES ?? 2);

const WIDE = [[-55, -10, 12], [-10, 34, 24], [34, 60, 12]] as const;
/**
 * Layers from the nearest: bit, radius it is shown at, where it was painted. The radii are true
 * distances squeezed to stay inside a 30 m camera far plane, whichever way the head looks.
 */
const LAYERS = [
  { bit: 1, radius: 10, az: stops(WIDE), el: stops([[14, 8, 12], [8, -14, 24], [-14, -34, 12]]) },
  { bit: 2, radius: 14, az: stops(WIDE), el: stops([[12, 8, 14], [8, -12, 24], [-12, -18, 12]]) },
  { bit: 4, radius: 18, az: stops(WIDE), el: stops([[13, 8, 18], [8, -6, 25], [-6, -9, 12]]) },
  { bit: 8, radius: 22, az: stops(WIDE), el: stops([[13, -4, 21]]) },
  { bit: 16, radius: 25, az: stops([[-55, 60, 14]]), el: stops([[16, -1, 16]]) },
];
const radiusAt = (d: number): number => LAYERS.find((layer) => layer.bit === layerAt(d))!.radius;

const workers = Array.from({ length: Math.min(8, availableParallelism()) }, () => new Worker(new URL("./town-worker.ts", import.meta.url)));

async function paint(bit: number, az: Stops, el: Stops, width: number, rows: number, samples: number): Promise<Painted> {
  const data = new Float32Array(width * rows * STRIDE);
  const queue: Job[] = [];
  for (let from = 0; from < rows; from += 24) queue.push({ bit, az, el, width, from, to: Math.min(rows, from + 24), samples });
  await Promise.all(workers.map(async (worker) => {
    for (let job = queue.shift(); job; job = queue.shift()) {
      const current = job;
      const answer = await new Promise<Float32Array>((resolve, reject) => {
        worker.onmessage = (event) => resolve(event.data as Float32Array);
        worker.onerror = (event) => reject(new Error(event.message));
        worker.postMessage(current);
      });
      data.set(answer, current.from * width * STRIDE);
    }
  }));
  return { data, width, height: rows };
}

/** Cuts away the empty border; the stops move with it, so angles stay where they were. */
function crop(painted: Painted, az: Stops, el: Stops): { painted: Painted; az: Stops; el: Stops } {
  let [left, top, right, bottom] = [painted.width, painted.height, 0, 0];
  for (let y = 0; y < painted.height; y++) {
    for (let x = 0; x < painted.width; x++) {
      if (painted.data[(y * painted.width + x) * STRIDE + 3] === 0) continue;
      left = Math.min(left, x);
      top = Math.min(top, y);
      right = Math.max(right, x + 1);
      bottom = Math.max(bottom, y + 1);
    }
  }
  if (right <= left) throw new Error("a layer came out empty");
  left = Math.max(0, left - 2);
  top = Math.max(0, top - 2);
  const width = Math.min(painted.width, right + 2) - left;
  const tall = Math.min(painted.height, bottom + 2) - top;
  const data = new Float32Array(width * tall * STRIDE);
  for (let y = 0; y < tall; y++) data.set(painted.data.subarray(((y + top) * painted.width + left) * STRIDE, ((y + top) * painted.width + left + width) * STRIDE), y * width * STRIDE);
  return { painted: { data, width, height: tall }, az: az.map(([a, p]) => [a, p - left] as const), el: el.map(([a, p]) => [a, p - top] as const) };
}

function walks(): Manifest["walks"] {
  const ground = (x: number, z: number): Point => [x, height(x, z), z];
  const walk = (figure: string, from: readonly [number, number], to: readonly [number, number], seconds: number, every: number, phase: number) => ({
    figure, from: ground(...from), to: ground(...to), seconds, every, phase,
    radius: radiusAt(Math.min(Math.hypot(...from), Math.hypot(...to))) - 0.4,
  });
  const skate = (figure: string, dx: number, r: number, seconds: number, phase: number) => ({
    figure,
    from: [POND_AT[0] + dx, pondLevel, POND_AT[1]] as Point,
    to: [POND_AT[0] + dx + r, pondLevel, POND_AT[1] + r * (POND.rz / POND.rx)] as Point,
    radius: radiusAt(POND.d) - 0.4, seconds, every: seconds, phase, round: true,
  });
  const path = (i: number, a: number, b: number) => [PATHS[i]![a]!, PATHS[i]![b]!] as const;
  return [
    skate("child", -0.9, 2.1, 9, 0),
    skate("friend", 1.3, 1.7, 7.5, 0.45),
    skate("child", 0.4, 3.4, 14, 0.7),
    walk("walker", ...path(0, 3, 6), 16, 47, 0),
    walk("carrier", ...path(5, 0, 1), 12, 61, 0.55),
    walk("dog", ...path(3, 1, 2), 6, 29, 0.3),
    walk("sledge", ...path(4, 2, 0), 24, 73, 0.15),
    walk("walker", ...path(4, 4, 2), 22, 89, 0.7),
    walk("walker", ...path(0, 2, 4), 9, 53, 0.4),
    walk("sleigh", ROAD[1]!, ROAD[6]!, 62, 170, 0.02),
  ];
}

await mkdir(out, { recursive: true });
const started = performance.now();
const village = buildVillage();
const layers: Layer[] = [];
const patches: Array<{ layer: number; kind: LightKind; seed: number; rect: [number, number, number, number]; pixels: Uint8Array }> = [];

for (const [index, spec] of LAYERS.entries()) {
  const full = await paint(spec.bit, spec.az, spec.el, spec.az.at(-1)![1], spec.el.at(-1)![1], SAMPLES);
  const cut = crop(full, spec.az, spec.el);
  const { painted } = cut;
  bloom(painted);
  await save(`${out}layer${index}.webp`, tone(painted), painted.width, painted.height);

  const cells: number[] = [];
  const columns = Math.ceil(painted.width / CELL);
  const found = new Map<number, [number, number, number, number]>();
  for (let y = 0; y < painted.height; y++) {
    for (let x = 0; x < painted.width; x++) {
      const o = (y * painted.width + x) * STRIDE;
      if (painted.data[o + 3]! > 0) {
        const cell = Math.floor(x / CELL) + Math.floor(y / CELL) * columns;
        if (cells.at(-1) !== cell && !cells.includes(cell)) cells.push(cell);
      }
      if (painted.data[o + 8]! <= 0) continue;
      const box = found.get(painted.data[o + 7]!) ?? found.set(painted.data[o + 7]!, [x, y, x, y]).get(painted.data[o + 7]!)!;
      box[0] = Math.min(box[0], x);
      box[1] = Math.min(box[1], y);
      box[2] = Math.max(box[2], x);
      box[3] = Math.max(box[3], y);
    }
  }
  for (const [id, [x0, y0, x1, y1]] of found) {
    const lamp = village.soup.lamps[id]!;
    const [w, h] = [x1 - x0 + 3, y1 - y0 + 3];
    const pixels = new Uint8Array(w * h * 2);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const [px, py] = [x0 - 1 + x, y0 - 1 + y];
        if (px < 0 || py < 0 || px >= painted.width || py >= painted.height) continue;
        const o = (py * painted.width + px) * STRIDE;
        if (painted.data[o + 7] !== id) continue;
        pixels[(y * w + x) * 2] = Math.round(painted.data[o + 8]! * 255);
        pixels[(y * w + x) * 2 + 1] = Math.round(painted.data[o + 9]! * 255);
      }
    }
    // The clock is one whole disc, even where only its rim caught a ray.
    patches.push({ layer: index, kind: lamp.kind, seed: lamp.seed, rect: [x0 - 1, y0 - 1, w, h], pixels });
  }
  layers.push({ radius: spec.radius, az: cut.az, el: cut.el, width: painted.width, height: painted.height, cells, lights: [] });
  console.log(`layer ${index}: ${painted.width}x${painted.height}, ${cells.length} cells, ${found.size} lit, ${((performance.now() - started) / 1000).toFixed(0)} s`);
}

const mask = packMask(patches);
await save(`${out}lights.webp`, mask.pixels, mask.width, mask.height, true);
patches.forEach((patch, i) => {
  const [x, y, w, h] = patch.rect;
  const [mx, my] = mask.places[i]!;
  layers[patch.layer]!.lights.push({ x, y, w, h, mx, my, kind: patch.kind, seed: patch.seed });
});

const figures = buildFigures();
const atlas = await paint(0, [[0, 0], [figures.width / PIXELS, figures.width]], [[0, 0], [-figures.height / PIXELS, figures.height]], figures.width, figures.height, 3);
bloom(atlas);
await save(`${out}figures.webp`, tone(atlas), atlas.width, atlas.height);
workers.forEach((worker) => worker.terminate());

const placed = (p: Vector3): Place => [p.x, p.y, p.z, radiusAt(Math.hypot(p.x, p.z)) - 0.3];
const manifest: Manifest = {
  layers,
  mask: { width: mask.width, height: mask.height },
  chimneys: village.chimneys.map(placed),
  fires: village.fires.map(placed),
  figures: figures.cells,
  atlas: { width: atlas.width, height: atlas.height },
  walks: walks(),
  // Behind the chapel: on the shell beyond the one the chapel is painted on.
  burst: [...village.burst, LAYERS[3]!.radius - 0.3],
};
await writeFile(`${out}village.json`, JSON.stringify(manifest, (_, value: unknown) => (typeof value === "number" ? Math.round(value * 1000) / 1000 : value)));
console.log(`done in ${((performance.now() - started) / 1000).toFixed(0)} s: ${patches.length} lit things`);
// Terminated workers can keep Bun alive after the last file is written.
process.exit(0);

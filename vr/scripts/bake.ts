/** Path traces the room's static light: two lightmap layers for the big surfaces, per vertex for the props. */
import { availableParallelism } from "node:os";
import { type PlaceName, PLACES } from "../src/places/statics";
import { axis, denoise, dilate, encode, png } from "./bake-image";
import { sampleAtlas } from "./bake-samples";
import { type Job, STRIDE } from "./bake-trace";

const started = performance.now();
/** `bun vr/scripts/bake.ts [room|hall|library]`; the room's files keep their plain names. */
const place = (process.argv[2] ?? "room") as PlaceName;
if (!(place in PLACES)) throw new Error(`unknown place ${place}`);
const prefix = place === "room" ? "" : `${place}-`;
const { statics, atlas } = PLACES[place].build();
const texels = sampleAtlas(atlas);

const vertexParts = statics.filter((s) => !s.lit && !s.ghost);
const vertices = vertexParts.reduce((sum, s) => sum + s.geometry.getAttribute("position").count, 0);
const vertexPosition = new Float32Array(vertices * 3);
const vertexNormal = new Float32Array(vertices * 3);
let offset = 0;
for (const { geometry } of vertexParts) {
  vertexPosition.set(geometry.getAttribute("position").array, offset);
  vertexNormal.set(geometry.getAttribute("normal").array, offset);
  offset += geometry.getAttribute("position").count * 3;
}

const workers = Array.from({ length: availableParallelism() }, () => new Worker(new URL("./bake-worker.ts", import.meta.url)));
async function trace(position: Float32Array, normal: Float32Array, away: Uint8Array, jitter: boolean): Promise<Float32Array> {
  const count = position.length / 3;
  const result = new Float32Array(count * STRIDE);
  const queue: Job[] = [];
  for (const flag of [false, true]) {
    let run: number[] = [];
    for (let i = 0; i < count; i++) {
      if (Boolean(away[i]) !== flag) continue;
      run.push(i);
      if (run.length === 1500) {
        queue.push(job(run, flag));
        run = [];
      }
    }
    if (run.length) queue.push(job(run, flag));
  }
  function job(ids: number[], flag: boolean): Job {
    const p = new Float32Array(ids.length * 3);
    const n = new Float32Array(ids.length * 3);
    ids.forEach((id, k) => {
      p.set(position.subarray(id * 3, id * 3 + 3), k * 3);
      n.set(normal.subarray(id * 3, id * 3 + 3), k * 3);
    });
    return { place, ids: Uint32Array.from(ids), position: p, normal: n, away: flag, jitter };
  }
  await Promise.all(workers.map(async (worker) => {
    for (let next = queue.shift(); next; next = queue.shift()) {
      const current = next;
      const answer = await new Promise<Float32Array>((resolve, reject) => {
        worker.onmessage = (event) => resolve(event.data as Float32Array);
        worker.onerror = (event) => reject(new Error(event.message));
        worker.postMessage(current);
      });
      current.ids.forEach((id, k) => result.set(answer.subarray(k * STRIDE, (k + 1) * STRIDE), id * STRIDE));
    }
  }));
  return result;
}

const atlasLight = await trace(texels.position, texels.normal, texels.away, true);
console.log(`lightmap ${atlas.width}x${atlas.height}, ${texels.position.length / 3} texels, ${((performance.now() - started) / 1000).toFixed(0)} s`);
const vertexLight = await trace(vertexPosition, vertexNormal, new Uint8Array(vertices), false);
for (const worker of workers) worker.terminate();

const [layerA, layerB, lean] = denoise(atlas, texels, atlasLight);
const publicFile = (name: string): URL => new URL(`../public/${prefix}${name}`, import.meta.url);
const sizes: number[] = [];
for (const [name, layer] of [["light-a.png", layerA], ["light-b.png", layerB]] as const) {
  const bytes = png(atlas.width, atlas.height, dilate(atlas, texels, layer));
  await Bun.write(publicFile(name), bytes);
  sizes.push(bytes.byteLength);
}
const leaning = png(atlas.width, atlas.height, dilate(atlas, texels, lean, axis));
await Bun.write(publicFile("light-dir.png"), leaning);
sizes.push(leaning.byteLength);

const file = new Uint8Array(8 + vertices * 6);
const litVertices = statics.filter((s) => s.lit && !s.ghost).reduce((sum, s) => sum + s.geometry.getAttribute("position").count, 0);
new Uint32Array(file.buffer, 0, 2).set([vertices, litVertices]);
let at = 8;
let from = 0;
for (const { geometry } of vertexParts) {
  const count = geometry.getAttribute("position").count;
  for (const layer of [0, 1]) {
    for (let i = from; i < from + count; i++) {
      const o = i * STRIDE;
      const contact = vertexLight[o + 12]!;
      for (let c = 0; c < 3; c++) file[at++] = encode((vertexLight[o + layer * 6 + c]! + vertexLight[o + layer * 6 + 3 + c]!) * contact);
    }
  }
  from += count;
}
await Bun.write(publicFile("bake.bin"), file);
const triangles = statics.filter((s) => !s.ghost).reduce((sum, s) => sum + s.geometry.getIndex()!.count / 3, 0);
const total = file.byteLength + sizes.reduce((sum, size) => sum + size, 0);
console.log(`${triangles} triangles, ${vertices} prop vertices, ${(total / 1024 / 1024).toFixed(2)} MB (${sizes.map((s) => `${(s / 1024) | 0} KB`).join(", ")}), ${((performance.now() - started) / 1000).toFixed(0)} s`);
if (total > 6 * 1024 * 1024) throw new Error("the room download is over 6 MB");

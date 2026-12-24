/** Paints strips of a layer: a ray per sample from the eye, or straight on for the figures. */
import { DoubleSide, Ray, Vector3 } from "three";
import { angleAt, direction, type Stops } from "../src/room/outside/projection";
import { buildFigures } from "./town-figures";
import { buildVillage } from "./town-scene";
import { createTracer } from "./town-trace";

export interface Job {
  /** Layer bit, or 0 for the figure atlas. */
  bit: number;
  az: Stops;
  el: Stops;
  width: number;
  from: number;
  to: number;
  samples: number;
}

/** Per pixel: colour sum, coverage, shine sum, lamp id, lamp coverage, bulb phase. */
export const STRIDE = 10;

let village: ReturnType<typeof createTracer> | undefined;
let figures: ReturnType<typeof createTracer> | undefined;

/** Small fast generator, so a pixel is painted the same way every time. */
function dice(seed: number): () => number {
  let state = seed | 1;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 4294967296;
  };
}

function paint(job: Job): Float32Array {
  const tracer = job.bit ? (village ??= createTracer(buildVillage().soup)) : (figures ??= createTracer(buildFigures().soup));
  const layer = tracer.layer(job.bit || 1);
  const out = new Float32Array(job.width * (job.to - job.from) * STRIDE);
  if (!layer) return out;
  const ray = new Ray();
  const view = new Vector3();
  const n = job.samples;
  for (let y = job.from; y < job.to; y++) {
    for (let x = 0; x < job.width; x++) {
      const o = ((y - job.from) * job.width + x) * STRIDE;
      const random = dice(Math.imul(x + 1, 73856093) ^ Math.imul(y + 1, 19349663) ^ Math.imul(job.bit + 7, 83492791));
      let lit = 0;
      for (let s = 0; s < n * n; s++) {
        const px = x + ((s % n) + 0.5) / n;
        const py = y + (Math.floor(s / n) + 0.5) / n;
        if (job.bit) {
          ray.origin.set(0, 0, 0);
          ray.direction.set(...direction(angleAt(job.az, px), angleAt(job.el, py)));
        } else {
          // The atlas is a wall of figures seen straight on; pixels are metres in the stops.
          ray.origin.set(angleAt(job.az, px), angleAt(job.el, py), 8);
          ray.direction.set(0, 0, -1);
        }
        const hit = layer.tree.raycastFirst(ray, DoubleSide);
        if (!hit || tracer.underside(layer.ids[hit.faceIndex!]!, ray.direction)) continue;
        view.copy(ray.direction);
        const got = tracer.shade(layer.ids[hit.faceIndex!]!, hit.point, view, job.bit ? hit.distance : 1, random);
        for (let c = 0; c < 3; c++) {
          out[o + c]! += got.color[c]!;
          out[o + 4 + c]! += got.shine[c]!;
        }
        out[o + 3]! += 1;
        if (got.lamp) {
          out[o + 7] = got.lamp;
          out[o + 9] = got.phase;
          lit++;
        }
      }
      for (let c = 0; c < 7; c++) out[o + c]! /= n * n;
      out[o + 8] = lit / (n * n);
    }
  }
  return out;
}

self.onmessage = (event: MessageEvent<Job>) => {
  const out = paint(event.data);
  postMessage(out, [out.buffer]);
};

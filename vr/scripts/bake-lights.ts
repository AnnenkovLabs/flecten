/** The emitters of the evening room. Layer 0 is lamp, window, moon, candles and bulbs; layer 1 is the fire. */
import { Vector3 } from "three";
import type { PointLight } from "../src/places/statics";
import { BULBS, CANDLES, FAR_YAW, FIRE, FIREPLACE, LAMP, onFarWall, onHearth, WINDOW } from "../src/room/layout";

export const LAYERS = 2;
const LAMP_LIGHT = [1.3, 0.9, 0.57] as const;
const SKY_LIGHT = [0.2, 0.31, 0.86] as const;
const MOON_LIGHT = [0.22, 0.34, 0.62] as const;
/** The lit village low in the middle of the view, over about an eighth of the pane. */
const VILLAGE_LIGHT = [0.06, 0.03, 0.009] as const;
const BULB_LIGHT = [0.02, 0.0098, 0.0032] as const;
const CANDLE_LIGHT = [0.06, 0.031, 0.01] as const;
const HEARTH_LIGHT = [0.14, 0.047, 0.009] as const;
const GLOW_LIGHT = [0.62, 0.235, 0.052] as const;
const MOON = new Vector3(0.2, 0.52, -0.83).normalize();

export function halton(i: number, base: number): number {
  let f = 1;
  let r = 0;
  for (let n = i + 1; n > 0; n = Math.floor(n / base)) {
    f /= base;
    r += f * (n % base);
  }
  return r;
}

export function createEmitters(clear: (from: Vector3, direction: Vector3, distance: number) => boolean) {
  const d = new Vector3();
  const light = new Vector3();
  const [ox, oz] = onFarWall(WINDOW.u0);
  const [ex, ez] = onFarWall(WINDOW.u1);
  const inward = new Vector3(-(ez - oz), 0, ex - ox).normalize();
  const skyArea = (WINDOW.u1 - WINDOW.u0) * (WINDOW.y1 - WINDOW.y0);
  const bulbs = BULBS.map(([u, y]) => {
    const [x, z] = onFarWall(u, 0.075);
    return new Vector3(x, y, z);
  });
  const candles = CANDLES.map(([dx, tip], i) => new Vector3(...onHearth(dx, tip + 0.04, FIREPLACE.depth + 0.11 + i * 0.045)));
  const front = new Vector3(Math.sin(FAR_YAW), 0, Math.cos(FAR_YAW));
  const hearth = new Vector3(...onHearth(0, 0.3, 0.17));

  const point = (p: Vector3, n: Vector3, at: Vector3, floor: number, falloff = 1): number => {
    d.subVectors(at, p);
    const distance = d.length();
    d.divideScalar(distance);
    const facing = n.dot(d);
    if (facing <= 0 || !clear(p, d, distance)) return 0;
    return facing / Math.max(distance * distance, floor) ** falloff;
  };
  const lamp = (p: Vector3, n: Vector3, u: number, v: number, w: number): number => {
    const y = 1 - 2 * u;
    const a = v * Math.PI * 2;
    const r = Math.sqrt(Math.max(0, 1 - y * y)) * LAMP.radius * Math.cbrt(w);
    light.set(LAMP.x + Math.cos(a) * r, LAMP.y + y * LAMP.radius * 0.66, LAMP.z + Math.sin(a) * r);
    // The paper shade lets more through its open bottom than out of its sides and top.
    const down = (light.y - p.y) / Math.max(light.distanceTo(p), 0.01);
    return point(p, n, light, 0.14, 0.8) * (0.58 + 0.42 * Math.max(0, down));
  };
  const sky = (p: Vector3, n: Vector3, u: number, v: number): number => {
    light.set(ox + (ex - ox) * u, WINDOW.y0 + (WINDOW.y1 - WINDOW.y0) * v, oz + (ez - oz) * u).addScaledVector(inward, 0.02);
    const towards = -d.subVectors(light, p).normalize().dot(inward);
    return towards > 0 ? point(p, n, light, 0.35) * towards * skyArea : 0;
  };
  /** A soft patch through the panes: the ray must leave through the window. */
  const moon = (p: Vector3, n: Vector3, u: number, v: number): number => {
    light.copy(MOON);
    light.x += (u - 0.5) * 0.05;
    light.y += (v - 0.5) * 0.05;
    light.normalize();
    const facing = n.dot(light);
    if (facing <= 0) return 0;
    const t = (oz - p.z - ((p.x - ox) * (ez - oz)) / (ex - ox)) / (light.z - (light.x * (ez - oz)) / (ex - ox));
    if (!(t > 0)) return 0;
    const along = (p.x + light.x * t - ox) / (ex - ox);
    const y = p.y + light.y * t;
    if (along < 0 || along > 1 || y < WINDOW.y0 || y > WINDOW.y1) return 0;
    return clear(p, light, t + 0.3) ? facing : 0;
  };
  const glow = (p: Vector3, n: Vector3, u: number, v: number): number => {
    // A sheet of flame just inside the opening; most of what leaves the recess leaves through it.
    light.set(FIRE.x + front.z * (u - 0.5) * 0.6, FIRE.y + (v - 0.5) * 0.36, FIRE.z - front.x * (u - 0.5) * 0.6).addScaledVector(front, 0.07);
    const out = -d.subVectors(light, p).normalize().dot(front);
    return out > -0.1 ? point(p, n, light, 0.05) * (0.25 + 0.75 * Math.max(0, out)) : 0;
  };

  const add = (into: Float32Array, layer: number, color: readonly number[], amount: number): void => {
    for (let c = 0; c < 3; c++) into[layer * 3 + c]! += color[c]! * amount;
  };
  /** `add`, also leaning the dominant direction towards where this light came from. */
  const direct = (into: Float32Array, lean: Vector3, layer: number, color: readonly number[], from: Vector3, amount: number): void => {
    add(into, layer, color, amount);
    lean.addScaledVector(from, (0.2126 * color[0]! + 0.7152 * color[1]! + 0.0722 * color[2]!) * amount);
  };
  return {
    /** Every emitter with full sampling, for direct light. `lean` gathers where it comes from. */
    all(p: Vector3, n: Vector3, spin: number, slide: number, into: Float32Array, lean: Vector3): void {
      into.fill(0);
      // `d` and `light` are read by `direct` only after the amount before them has set them.
      for (let i = 0; i < 14; i++) direct(into, lean, 0, LAMP_LIGHT, d, lamp(p, n, (i + slide) / 14, (halton(i, 3) + spin) % 1, (halton(i, 5) + slide) % 1) / 14);
      for (let i = 0; i < 8; i++) {
        const u = (halton(i, 2) + spin) % 1;
        const v = (halton(i, 3) + slide) % 1;
        direct(into, lean, 0, SKY_LIGHT, d, sky(p, n, u, v) / 8);
        direct(into, lean, 0, VILLAGE_LIGHT, d, sky(p, n, 0.3 + 0.4 * u, 0.3 * v) / 8);
      }
      for (let i = 0; i < 6; i++) direct(into, lean, 0, MOON_LIGHT, light, moon(p, n, (i + spin) / 6, (halton(i, 3) + slide) % 1) / 6);
      // Neighbouring bulbs share one ray; far ones add nothing the eye can see.
      for (let i = 1; i < bulbs.length; i += 3) {
        if (bulbs[i]!.distanceToSquared(p) < 5) direct(into, lean, 0, BULB_LIGHT, d, point(p, n, bulbs[i]!, 0.016) * 3);
      }
      for (const candle of candles) direct(into, lean, 0, CANDLE_LIGHT, d, point(p, n, light.copy(candle), 0.02) / 2);
      for (let i = 0; i < 4; i++) {
        light.copy(hearth);
        light.x += ((halton(i, 2) + spin) % 1) * 0.4 - 0.2;
        light.y += ((halton(i, 3) + slide) % 1) * 0.1 - 0.05;
        direct(into, lean, 1, HEARTH_LIGHT, d, point(p, n, light, 0.03) / 4);
      }
      for (let i = 0; i < 5; i++) direct(into, lean, 1, GLOW_LIGHT, d, glow(p, n, (i + spin) / 5, (halton(i, 3) + slide) % 1) / 5);
    },
    /** One sample of each, for bounce hits. */
    one(p: Vector3, n: Vector3, i: number, into: Float32Array): void {
      into.fill(0);
      add(into, 0, LAMP_LIGHT, lamp(p, n, halton(i, 2), halton(i, 3), halton(i, 5)));
      add(into, 0, SKY_LIGHT, sky(p, n, halton(i, 5), halton(i, 7)));
      add(into, 0, VILLAGE_LIGHT, sky(p, n, 0.3 + 0.4 * halton(i, 5), 0.3 * halton(i, 7)));
      add(into, 0, MOON_LIGHT, moon(p, n, halton(i, 2), halton(i, 5)));
      // A wider floor at bounces keeps single bulbs from leaving blotches.
      add(into, 0, BULB_LIGHT, point(p, n, bulbs[i % bulbs.length]!, 0.25) * bulbs.length);
      light.copy(hearth);
      add(into, 1, HEARTH_LIGHT, point(p, n, light, 0.08));
      add(into, 1, GLOW_LIGHT, glow(p, n, halton(i, 7), halton(i, 2)));
    },
  };
}

/**
 * The hall and the library: lamps as small spheres. A `small` one stands for many like it (string bulbs),
 * so a bounce picks one of them.
 */
export function createPointEmitters(
  clear: (from: Vector3, direction: Vector3, distance: number) => boolean,
  lamps: readonly PointLight[],
): ReturnType<typeof createEmitters> {
  const d = new Vector3();
  const at = new Vector3();
  const big = lamps.filter((lamp) => !lamp.small);
  const small = lamps.filter((lamp) => lamp.small);
  const reach = (p: Vector3, n: Vector3, lamp: PointLight, u: number, v: number, w: number): number => {
    const y = 1 - 2 * u;
    const a = v * Math.PI * 2;
    const r = Math.sqrt(Math.max(0, 1 - y * y)) * lamp.radius * Math.cbrt(w);
    at.set(lamp.at[0] + Math.cos(a) * r, lamp.at[1] + y * lamp.radius * Math.cbrt(w), lamp.at[2] + Math.sin(a) * r);
    d.subVectors(at, p);
    const distance = d.length();
    d.divideScalar(distance);
    const facing = n.dot(d);
    if (facing <= 0 || !clear(p, d, distance)) return 0;
    return facing / Math.max(distance * distance, lamp.floor);
  };
  const add = (into: Float32Array, lamp: PointLight, amount: number): void => {
    for (let c = 0; c < 3; c++) into[lamp.layer * 3 + c]! += lamp.color[c]! * amount;
  };
  return {
    all(p, n, spin, slide, into, lean) {
      into.fill(0);
      const one = (lamp: PointLight, rays: number): void => {
        for (let i = 0; i < rays; i++) {
          const amount = reach(p, n, lamp, (i + slide) / rays, (halton(i, 3) + spin) % 1, (halton(i, 5) + slide) % 1) / rays;
          add(into, lamp, amount);
          lean.addScaledVector(d, (0.2126 * lamp.color[0] + 0.7152 * lamp.color[1] + 0.0722 * lamp.color[2]) * amount);
        }
      };
      for (const lamp of big) one(lamp, lamp.rays);
      for (const lamp of small) if (at.set(...lamp.at).distanceToSquared(p) < 5) one(lamp, lamp.rays);
    },
    one(p, n, i, into) {
      into.fill(0);
      for (const lamp of big) add(into, lamp, reach(p, n, lamp, halton(i, 2), halton(i, 3), halton(i, 5)));
      const lamp = small[i % small.length];
      if (!lamp) return;
      // A wider floor at bounces keeps single bulbs from leaving blotches.
      add(into, lamp, reach(p, n, { ...lamp, floor: Math.max(lamp.floor, 0.25) }, 0.5, halton(i, 3), 1) * small.length);
    },
  };
}

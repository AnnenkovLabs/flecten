/** Puts the whole village together. Deterministic, so every worker builds the very same one. */
import { Vector3 } from "three";
import { seeded } from "../src/room/geometry";
import type { Point } from "../src/room/outside/projection";
import { chapel } from "./town-chapel";
import { cottage } from "./town-cottage";
import { buildGround, height, near, POND_AT } from "./town-ground";
import { noise } from "./town-noise";
import { at, BROOK, CAMPFIRE, CHAPEL, type CottageSpec, COTTAGES, PATHS, type Spot, TREE } from "./town-plan";
import { fence, buildProps } from "./town-props";
import { createSoup, type Soup } from "./town-soup";
import { birch, fir } from "./town-trees";

/** Which painted layer holds a thing standing this far away. */
export const layerAt = (d: number): number => (d < 29 ? 1 : d < 44 ? 2 : d < 82 ? 4 : d < 440 ? 8 : 16);

export interface Village {
  soup: Soup;
  chimneys: Vector3[];
  fires: Vector3[];
  clock: Point;
  clockRadius: number;
  burst: Point;
}

/** Firs and birches in groves, leaving the ways, the water and the fronts of the houses open. */
function scatter(soup: Soup): void {
  const random = seeded(2024);
  const houses = [...COTTAGES, { az: CHAPEL.az, d: CHAPEL.d, width: 6, depth: 6 }, { az: TREE.az, d: TREE.d, width: 7, depth: 7 }, { az: CAMPFIRE.az, d: CAMPFIRE.d, width: 4, depth: 4 }];
  const free = (x: number, z: number, az: number, d: number, tall: number): boolean => {
    if (near(BROOK, x, z)[0] < 2) return false;
    if (Math.hypot(x - POND_AT[0], z - POND_AT[1]) < 7) return false;
    if (PATHS.some((path) => near(path, x, z)[0] < 1.6)) return false;
    return houses.every((house) => {
      const [hx, hz] = at(house.az, house.d);
      if (Math.hypot(x - hx, z - hz) < Math.max(house.width, house.depth) / 2 + 1.7) return false;
      // Nothing tall stands between the window and the front of a house.
      const half = ((Math.atan2(house.width / 2, house.d) * 180) / Math.PI) * 0.85;
      return !(Math.abs(az - house.az) < half && d < house.d && d > house.d * 0.55 && tall > 1.6);
    });
  };
  let placed = 0;
  for (let i = 0; i < 4000 && placed < 190; i++) {
    const az = -66 + random() * 132;
    const d = 12 + random() ** 0.8 * 68;
    const [x, z] = at(az, d);
    if (noise(x / 8 + 5, z / 8) < 0.52) continue;
    const tall = random() < 0.25 ? 0.9 + random() : 2 + random() ** 1.6 * 5;
    if (!free(x, z, az, d, tall)) continue;
    soup.layer = layerAt(d);
    if (random() < 0.17 && tall > 2.5) birch(soup, x, height(x, z), z, tall * 1.1, i);
    else fir(soup, x, height(x, z), z, tall, i, d > 46 ? 8 : 11);
    placed++;
  }
  // A few placed by hand, to frame the view and to stand between the houses.
  const chosen = [[-34, 17, 6.2, 0], [-27, 19, 3.6, 0], [41, 18, 6.8, 0], [36, 17.5, 3.4, 1], [30.5, 30, 4.6, 0], [23.5, 43, 5.2, 0], [1.5, 34, 3.4, 1], [-1, 41, 5.6, 0], [27.6, 53, 5, 0], [31, 50, 4.2, 0], [15.5, 62, 6.8, 0], [31, 26.5, 2.4, 0], [-13, 22, 4.4, 1], [8.5, 57, 6, 0], [27, 27.5, 1.6, 0], [44, 29, 5.5, 0]] as const;
  chosen.forEach(([az, d, tall, kind], i) => {
    const [x, z] = at(az, d);
    soup.layer = layerAt(d);
    if (kind) birch(soup, x, height(x, z), z, tall * 1.15, 500 + i);
    else fir(soup, x, height(x, z), z, tall, 600 + i, 13);
  });

  // The dark forest behind, and what grows on the hills.
  soup.layer = 8;
  for (let i = 0; i < 1500; i++) {
    const far = i > 900;
    const az = -75 + random() * 150;
    const d = far ? 135 + random() * 190 : 82 + random() * 48;
    const [x, z] = at(az, d);
    if (noise(x / 26, z / 26 + 9) < (far ? 0.56 : 0.44)) continue;
    fir(soup, x, height(x, z), z, 2.6 + random() ** 1.5 * (far ? 7.5 : 6.5), 3000 + i, 6, far ? 0.55 : 0.65);
  }
}

export function buildVillage(): Village {
  const soup = createSoup();
  const chimneys: Vector3[] = [];
  const fires: Vector3[] = [];
  buildGround(soup);

  COTTAGES.forEach((spec, i) => {
    soup.layer = layerAt(spec.d);
    const front = cottage(soup, spec, height, chimneys);
    if (![0, 1, 3, 4, 6].includes(i)) return;
    const out = (x: number, z: number): Spot => {
      const p = new Vector3(x, 0, z).applyMatrix4(front);
      return [p.x, p.z];
    };
    const half = (spec.gable ? spec.depth : spec.width) / 2;
    // A crooked fence before the house, open where the path comes in.
    fence(soup, [out(-half - 1.3, 0.3), out(-half - 1.0, 2.9), out(-half * 0.45 - 0.7, 3.2)], spec.seed);
    fence(soup, [out(-half * 0.45 + 1.0, 3.3), out(half + 0.9, 3.0), out(half + 1.3, 0.2)], spec.seed + 1);
  });

  // Single cabins on the far hills.
  soup.layer = 8;
  const hill: CottageSpec[] = [[-12, 150], [8, 196], [27, 162], [39, 230], [-33, 205]].map(([az, d], i) => ({ az: az!, d: d!, turn: (i * 37) % 50 - 25, width: 6.5, depth: 4.8, wall: 2.7, pitch: 46, timber: "plank", gable: i % 2 === 0, porch: false, dormer: false, shutters: 0x35527c, seed: 700 + i * 13 }));
  for (const spec of hill) cottage(soup, spec, height, chimneys.slice(0, 0));

  soup.layer = layerAt(CHAPEL.d);
  const church = chapel(soup);
  buildProps(soup, layerAt, fires);
  scatter(soup);
  return { soup, chimneys, fires, clock: church.clock, clockRadius: church.radius, burst: church.burst };
}

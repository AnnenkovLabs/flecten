// Walls of clear blue ice with bright edges, seen through: one half to step away from, or a beam to squat
// under.
import {
  BoxGeometry,
  DynamicDrawUsage,
  InstancedMesh,
  Matrix4,
  ShaderMaterial,
  Vector3,
} from "three";
import type { Frame } from "../contracts";
import { FINISH } from "../room/glsl";
import type { Wall } from "./chart";
import { ahead, FLIGHT, type Lanes, SPEED } from "./track";
import type { Kit, Place, Target } from "./types";

/** How far the head has to be from the middle to clear a half wall, and under the eyes to clear a beam. */
const ASIDE = 0.13;
const UNDER = 0.2;
/** Where the beam's lower face sits under the standing eyes. */
const BEAM = 0.23;
const INSTANCES = 4;

interface Passing {
  wall: Wall | undefined;
  swept: boolean;
  touched: boolean;
  done: boolean;
}

export interface Walls {
  object: InstancedMesh;
  add(wall: Wall): void;
  update(frame: Frame, at: number, place: Place, lanes: Lanes): void;
  targets(into: Target[], count: number, at: number, place: Place, lanes: Lanes): number;
  clear(): void;
}

function material(): ShaderMaterial {
  return new ShaderMaterial({
    transparent: true,
    depthWrite: false,
    vertexShader: /* glsl */ `
      varying vec3 vMetres, vHalf, vNormal, vView;
      void main() {
        vec3 size = vec3(length(instanceMatrix[0].xyz), length(instanceMatrix[1].xyz), length(instanceMatrix[2].xyz));
        vMetres = position * size;
        vHalf = size * 0.5;
        vNormal = normal;
        vec4 at = modelMatrix * instanceMatrix * vec4(position, 1.0);
        vView = cameraPosition - at.xyz;
        gl_Position = projectionMatrix * viewMatrix * at;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vMetres, vHalf, vNormal, vView;
      float hash(vec3 p) { return fract(sin(dot(p, vec3(12.9898, 78.233, 37.719))) * 43758.5453); }
      // Round bubbles, one in a few cells, as rings with a spark on top.
      float bubbles(vec3 p, float cells) {
        vec3 cell = floor(p * cells);
        float lot = hash(cell);
        vec3 q = fract(p * cells) - 0.5 - (vec3(hash(cell + 1.0), hash(cell + 2.0), hash(cell + 3.0)) - 0.5) * 0.4;
        float r = 0.1 + 0.18 * hash(cell + 4.0);
        float d = length(q);
        float ring = smoothstep(r * 0.55, r, d) * (1.0 - smoothstep(r, r * 1.15, d));
        float spark = 1.0 - smoothstep(0.0, r * 0.35, length(q - vec3(-0.35, 0.4, 0.0) * r));
        return step(0.62, lot) * (ring + spark);
      }
      void main() {
        // Icicles under a beam: the lower face ends ragged.
        if (vHalf.y < 0.2) {
          float drip = hash(floor(vec3(vMetres.x * 22.0, 0.0, vMetres.z * 7.0)));
          if (vMetres.y < -vHalf.y + 0.05 * drip * drip) discard;
        }
        // Metres to the two nearest faces: the smaller of the other two is the way to an edge.
        vec3 d = vHalf - abs(vMetres);
        float edge = max(min(d.x, d.y), min(max(d.x, d.y), d.z));
        vec3 v = normalize(vView);
        float slant = pow(1.0 - abs(dot(vNormal, v)), 3.0);
        // Bubbles lie inside the ice, so they shift against its face as the head moves.
        float inside = bubbles(vMetres - v * 0.1, 7.0) + bubbles(vMetres - v * 0.22, 11.0) * 0.6;
        float line = 1.0 - smoothstep(0.012, 0.028, edge);
        float glow = exp(-edge * 16.0);
        vec3 ice = vec3(0.3, 0.8, 1.3);
        vec3 col = vec3(0.04, 0.2, 0.45) * (1.0 + slant) + ice * (line + glow * 0.3) + ice * inside * 0.45;
        float alpha = 0.16 + slant * 0.25 + glow * 0.3 + line * 0.75 + inside * 0.35;
        gl_FragColor = vec4(col, min(alpha, 0.95));
        ${FINISH}
      }`,
  });
}

export function createWalls(kit: Kit): Walls {
  const object = new InstancedMesh(new BoxGeometry(1, 1, 1), material(), INSTANCES);
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  object.frustumCulled = false;
  object.count = 0;
  const pool: Passing[] = Array.from({ length: 4 }, () => ({
    wall: undefined,
    swept: false,
    touched: false,
    done: false,
  }));
  const matrix = new Matrix4();
  const size = new Vector3();
  const head = new Vector3();
  let drawn = 0;

  const box = (x: number, y: number, z: number, w: number, h: number, d: number): void => {
    if (drawn >= INSTANCES) return;
    matrix.makeScale(w, h, d).setPosition(size.set(x, y, z));
    object.setMatrixAt(drawn++, matrix);
    kit.impacts.box(x, y, z, w, h, d);
  };

  return {
    object,
    add(wall) {
      const slot = pool.find((p) => !p.wall) ?? pool[0]!;
      Object.assign(slot, { wall, swept: false, touched: false, done: false });
    },
    update(frame, at, place, lanes) {
      drawn = 0;
      const eyes = frame.head.position;
      for (const passing of pool) {
        const wall = passing.wall;
        if (!wall || at < wall.at - FLIGHT) continue;
        const front = lanes.plane - ahead(wall.at - at);
        const back = lanes.plane - ahead(wall.at + wall.length - at);
        if (back > eyes.z + 1.6) {
          passing.wall = undefined;
          continue;
        }
        const depth = Math.max(0.05, front - back);
        const z = (front + back) / 2;
        const bottom = place.eye - BEAM;
        if (wall.side === 0) {
          box(lanes.x, bottom + 0.11, z, 2.3, 0.27, depth);
        } else {
          const tall = place.eye + 0.4;
          box(lanes.x + wall.side * 0.66, tall / 2, z, 1.26, tall, depth);
        }
        if (!passing.swept && front > eyes.z - 2.5) {
          passing.swept = true;
          kit.effects.play("wall", 0.8, 0, wall.side === 0 ? 0.85 : 1);
        }
        if (passing.done || front < eyes.z - 0.08) continue;
        const inside =
          wall.side === 0 ? eyes.y > place.eye - UNDER : wall.side * (eyes.x - lanes.x) > -ASIDE;
        if (inside && back < eyes.z + 0.08) kit.impacts.buried();
        if (inside && !passing.touched) {
          passing.touched = true;
          kit.points.miss();
          kit.arena.miss();
          kit.effects.play("crush", 0.7, 0, 0.7);
          kit.buzz(0, "wall");
          kit.buzz(1, "wall");
        }
        if (back < eyes.z + 0.08) continue;
        passing.done = true;
        if (passing.touched) continue;
        head.set(eyes.x + wall.side * -0.3, eyes.y + (wall.side === 0 ? 0.1 : -0.2), eyes.z - 0.7);
        kit.points.hit(1, 100, head);
        kit.effects.play("whoosh", 0.7);
      }
      object.count = drawn;
      object.instanceMatrix.needsUpdate = true;
    },
    targets(into, count, at, place, lanes) {
      let n = count;
      for (const { wall, done } of pool) {
        if (!wall || done || at < wall.at - FLIGHT) continue;
        into[n] ??= { kind: "wall", position: new Vector3(), hand: -1, angle: 0, due: 0 };
        const target = into[n++]!;
        target.kind = "wall";
        target.hand = -1;
        target.position.set(
          lanes.x - wall.side * (ASIDE + 0.17),
          wall.side === 0 ? place.eye - UNDER - 0.1 : place.eye,
          place.head.z,
        );
        // The head stands behind the striking plane, so it is reached a little later.
        target.due = wall.at - at + (place.head.z - lanes.plane) / SPEED - 0.02;
        target.hold = wall.length + 0.03;
      }
      return n;
    },
    clear() {
      for (const passing of pool) passing.wall = undefined;
      object.count = drawn = 0;
    },
  };
}

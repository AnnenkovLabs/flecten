/** Everything that moves out there, as one set of instanced cards: people, smoke, little fires, fireworks. */
import {
  BufferAttribute,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Mesh,
  ShaderMaterial,
  type Texture,
  Vector3,
  type Vector4,
} from "three";
import { seeded } from "../geometry";
import { NOISE, OUTPUT } from "./glsl";
import {
  angles,
  direction,
  EYE,
  type Manifest,
  type Place,
  type Point,
  RADIANS,
} from "./projection";

/** Each burst: degrees right of and above the point behind the chapel, and its size. */
const BURSTS: ReadonlyArray<readonly [number, number, number]> = [
  [-8, -2.6, 1],
  [1, -3.8, 0.65],
  [-13, -1.2, 0.85],
  [3, -1.6, 0.7],
  [-3.5, -4.6, 1.2],
];
/** Seconds from one burst to the next: never more than one bright change a second. */
const BETWEEN = 1.15;
/** How long a burst takes to die, and how long its rocket climbs before it. */
const BURNS = 2.6;
const RISES = 0.9;
const PUFFS = 8;
const SPARKS = 72;
const SEGMENTS = 3;
/** Degrees from the middle of a burst of size 1 to its edge. */
const SPREAD = 4.2;
/** Warm gold, rose, pale blue. */
const COLOURS: ReadonlyArray<readonly [number, number, number]> = [
  [1, 0.62, 0.16],
  [1, 0.24, 0.42],
  [0.34, 0.6, 1],
];
const FIGURE = 0;
const SMOKE = 1;
const FLAME = 2;
const SPARK = 3;
const HALO = 4;

export interface Life {
  mesh: Mesh;
  /** Starts the fireworks. */
  launch(time: number): void;
  /** Moves the figures; writes the light the fireworks throw into `flare`. */
  update(time: number, gust: number, flare: Vector4): void;
}

/** A true point drawn on the shell of its layer: where, and by how much it has shrunk. */
function onShell([x, y, z]: Point, radius: number, out: Vector3): number {
  const scale = radius / Math.hypot(x, y, z);
  out.set(EYE[0] + x * scale, EYE[1] + y * scale, EYE[2] + z * scale);
  return scale;
}

export function createLife(manifest: Manifest, atlas: Texture, halos: Vector3[]): Life {
  const walks = manifest.walks;
  const idle =
    walks.length + manifest.chimneys.length * PUFFS + manifest.fires.length * 5 + halos.length;
  // The sparks come last, so they can be left out of the draw while nothing is being celebrated.
  const count = idle + BURSTS.length * SPARKS * SEGMENTS;
  const place = new Float32Array(count * 3);
  const size = new Float32Array(count * 2);
  const cell = new Float32Array(count * 4);
  /** kind, seed, opacity, mirrored */
  const what = new Float32Array(count * 4);
  const random = seeded(61);
  const point = new Vector3();
  let next = walks.length;
  const put = (kind: number, seed: number, w: number, h: number): void => {
    place.set(point.toArray(), next * 3);
    size.set([w, h], next * 2);
    what.set([kind, seed, 1, 0], next * 4);
    next++;
  };
  const scatter = (from: Place[], each: number, add: (scale: number, i: number) => void): void => {
    for (const spot of from) {
      for (let i = 0; i < each; i++) add(onShell([spot[0], spot[1], spot[2]], spot[3], point), i);
    }
  };
  scatter(manifest.chimneys, PUFFS, (scale, i) =>
    put(SMOKE, (i + random() * 0.4) / PUFFS, scale, scale),
  );
  scatter(manifest.fires, 5, (scale, i) => {
    point.x += (i - 2) * 0.13 * scale;
    put(
      FLAME,
      random(),
      (0.36 - Math.abs(i - 2) * 0.05) * scale,
      (0.95 - Math.abs(i - 2) * 0.22) * scale,
    );
  });
  for (const halo of halos) {
    point.copy(halo);
    put(HALO, random(), 0.75, 0.75);
  }
  const [bx, by, bz, shell] = manifest.burst;
  const [az, el] = angles(bx, by, bz);
  BURSTS.forEach(([right, up, big], k) => {
    point
      .fromArray(direction(az + right, el + up))
      .multiplyScalar(shell)
      .add(new Vector3(...EYE));
    const reach = shell * Math.tan(SPREAD * RADIANS) * big;
    for (let n = 0; n < SPARKS * SEGMENTS; n++) {
      put(SPARK, k * 1000 + Math.floor(n / SEGMENTS) * 4 + (n % SEGMENTS), reach, big);
      what[(next - 1) * 4 + 2] = big;
    }
  });

  const geometry = new InstancedBufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-0.5, 0, 0, 0.5, 0, 0, -0.5, 1, 0, 0.5, 1, 0]), 3),
  );
  geometry.setIndex([0, 1, 2, 2, 1, 3]);
  const attributes = [
    new InstancedBufferAttribute(place, 3),
    new InstancedBufferAttribute(size, 2),
    new InstancedBufferAttribute(cell, 4),
    new InstancedBufferAttribute(what, 4),
  ];
  ["place", "size", "cell", "what"].forEach((name, i) => {
    geometry.setAttribute(name, attributes[i]!);
  });
  geometry.instanceCount = idle;

  const uniforms = {
    atlas: { value: atlas },
    time: { value: 0 },
    gust: { value: 0 },
    start: { value: -1000 },
    colours: { value: COLOURS.map(([r, g, b]) => new Vector3(r, g, b)) },
  };
  const material = new ShaderMaterial({
    uniforms,
    transparent: true,
    premultipliedAlpha: true,
    depthWrite: false,
    side: 2,
    vertexShader: /* glsl */ `
      attribute vec3 place;
      attribute vec2 size;
      attribute vec4 cell, what;
      uniform float time, gust, start;
      uniform vec3 colours[${COLOURS.length}];
      varying vec2 at, local;
      varying vec4 tone;
      varying float kind;
      ${NOISE}
      // Where a spark is, this long after its burst: thrown out fast, slowed by the air, then falling.
      vec3 spark(vec3 centre, vec3 thrown, float t) {
        return centre + thrown * (1.0 - exp(-1.8 * t)) - vec3(0.0, 0.14 * t * t, 0.0);
      }
      void main() {
        kind = what.x;
        float seed = what.y;
        vec3 p = place;
        vec2 s = size;
        vec2 corner = position.xy;
        tone = vec4(1.0, 1.0, 1.0, what.z);
        local = vec2(corner.x * 2.0, corner.y);
        at = cell.xy + vec2(what.w > 0.5 ? 0.5 - corner.x : corner.x + 0.5, 1.0 - corner.y) * cell.zw;
        if (kind > ${SMOKE - 0.5} && kind < ${SMOKE + 0.5}) {
          // Straight up in still air, leaning with the gusts.
          float age = fract(seed + time * 0.045), k = size.x;
          p += vec3(age * age * (0.25 + gust * 2.6) + sin(age * 6.0 + seed * 20.0 + time * 0.4) * 0.16 * age, age * 3.2, 0.0) * k;
          s = vec2((0.45 + age * 1.5) * k);
          corner.y -= 0.5;
          local.y = corner.y * 2.0;
          tone.a = smoothstep(0.0, 0.1, age) * (1.0 - age) * (1.0 - age);
        } else if (kind > ${FLAME - 0.5} && kind < ${FLAME + 0.5}) {
          s.y *= 0.65 + 0.7 * noise(vec2(time * 5.0 + seed * 40.0, seed));
          p.x += (noise(vec2(seed * 9.0, time * 3.0)) - 0.5) * s.x * 0.5;
        } else if (kind > ${SPARK - 0.5} && kind < ${SPARK + 0.5}) {
          // One card per third of a trail, from where the spark was to where it is.
          float k = floor(seed / 1000.0), rest = seed - k * 1000.0;
          float i = floor(rest / 4.0), part = rest - i * 4.0;
          float t = time - start - k * ${BETWEEN};
          // Before the burst only the first spark shows: it is the rocket.
          if (t < -${RISES} || t > ${BURNS} || (t < 0.0 && i > 0.5)) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
          float big = what.z, width, bright;
          vec3 head, tail, colour;
          if (t < 0.0) {
            float lead = max(0.0, part * 0.09 - t) / ${RISES}, trail = max(0.0, (part + 1.0) * 0.09 - t) / ${RISES};
            head = place - vec3(0.0, size.x * 2.4 * lead * lead, 0.0);
            tail = place - vec3(0.0, size.x * 2.4 * trail * trail, 0.0);
            colour = vec3(1.0, 0.7, 0.36);
            width = 0.11 - part * 0.02;
            bright = smoothstep(-${RISES}, -0.7, t);
          } else {
            float up = 1.0 - 2.0 * (i + 0.5) / ${SPARKS}.0, ring = sqrt(1.0 - up * up), turn = i * 2.39996 + k;
            vec3 thrown = vec3(cos(turn) * ring, up, sin(turn) * ring) * size.x * (0.82 + hash(vec2(k, i)) * 0.3);
            // The older the spark the longer its memory, so the trail keeps its length and shows the fall as a curve.
            float lag = 0.1 + 0.12 * t;
            head = spark(place, thrown, max(0.0, t - part * lag));
            tail = spark(place, thrown, max(0.0, t - (part + 1.0) * lag));
            colour = colours[int(mod(k, ${COLOURS.length}.0))];
            width = (0.17 - part * 0.035) * (0.6 + 0.4 * big);
            bright = smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.8, ${BURNS}, t)) * (0.92 + 0.08 * sin(t * 6.0 + i));
          }
          // The whole trail thins and dims from the spark back to where it has been.
          float lit = 1.0 - (part + 1.0 - corner.y) / ${SEGMENTS}.0;
          width *= 0.4 + 0.6 * lit;
          vec3 along = head - tail;
          float len = length(along);
          vec3 dir = len > 0.001 ? along / len : vec3(0.0, 1.0, 0.0);
          // The leading third gets a round head; the others meet end to end.
          float reach = corner.y * (len + (part < 0.5 ? width * 0.5 : 0.0));
          vec3 side = normalize(cross(dir, vec3(${EYE.join(", ")}) - tail));
          local = vec2(corner.x * 2.0, (reach - len) / (width * 0.5));
          tone = vec4(colour, bright * lit);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(tail + dir * reach + side * corner.x * width, 1.0);
          return;
        } else if (kind > ${HALO - 0.5}) {
          corner.y -= 0.5;
          local.y = corner.y * 2.0;
          tone = vec4(1.0, 0.55, 0.2, 0.9 + 0.1 * noise(vec2(time * 2.7, seed * 8.0)));
        }
        vec3 toEye = vec3(${EYE.join(", ")}) - p;
        vec3 right = normalize(cross(vec3(0.0, 1.0, 0.0), toEye));
        p += right * corner.x * s.x + vec3(0.0, corner.y * s.y, 0.0);
        gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D atlas;
      uniform float time;
      varying vec2 at, local;
      varying vec4 tone;
      varying float kind;
      ${NOISE}
      void main() {
        vec3 c;
        float cover = 0.0;
        if (kind < ${FIGURE + 0.5}) {
          vec4 texel = texture2D(atlas, at);
          cover = smoothstep(0.15, 0.85, texel.a) * tone.a;
          c = texel.rgb;
        } else if (kind < ${SMOKE + 0.5}) {
          float wisp = noise(local * 2.3 + vec2(0.0, -time * 0.25));
          cover = max(0.0, 1.0 - length(local)) * (0.45 + wisp) * tone.a;
          c = vec3(0.34, 0.31, 0.52);
        } else if (kind < ${FLAME + 0.5}) {
          float y = local.y;
          float body = max(0.0, 1.0 - abs(local.x + (noise(vec2(y * 4.0 - time * 7.0, local.x)) - 0.5) * 0.6 * y) / max(0.05, sqrt(max(0.0, 1.0 - y)) * 0.9)) * smoothstep(0.0, 0.12, y);
          c = mix(vec3(1.0, 0.2, 0.03), vec3(1.0, 0.75, 0.3), body * (1.0 - y)) * body;
        } else if (kind < ${SPARK + 0.5}) {
          // A soft line with a warm core; its cover keeps the colour from washing white over the sky.
          float r = max(0.0, 1.0 - length(vec2(local.x, max(0.0, local.y))));
          float glow = min(1.0, r * (0.5 + 1.5 * r) * tone.a);
          c = tone.rgb * glow * 1.1 + vec3(0.2) * glow * r * r * r;
          cover = glow * 0.9;
        } else {
          float r = max(0.0, 1.0 - length(local));
          c = tone.rgb * r * r * r * 0.5 * tone.a;
        }
        // Premultiplied: light without cover adds to what is behind it.
        gl_FragColor = vec4(c, 1.0);
        ${OUTPUT}
        gl_FragColor = vec4(gl_FragColor.rgb * (kind < ${SMOKE + 0.5} ? cover : 1.0), cover);
      }`,
  });
  const mesh = new Mesh(geometry, material);
  mesh.frustumCulled = false;
  mesh.renderOrder = 2;

  const from = new Vector3();
  const to = new Vector3();
  return {
    mesh,
    launch(time) {
      uniforms.start.value = time + RISES + 0.1;
    },
    update(time, gust, flare) {
      uniforms.time.value = time;
      uniforms.gust.value = gust;
      walks.forEach((walk, n) => {
        const figure = manifest.figures[walk.figure]!;
        const scale = walk.radius / Math.hypot(...walk.from);
        const t = (time + walk.phase * walk.every) % walk.every;
        const done = t / walk.seconds;
        let x: number;
        let y: number;
        let z: number;
        let mirrored: boolean;
        let travelled: number;
        let shown = 1;
        if (walk.round) {
          const angle = done * Math.PI * 2;
          const rx = walk.to[0] - walk.from[0];
          const rz = walk.to[2] - walk.from[2];
          x = walk.from[0] + Math.cos(angle) * rx;
          y = walk.from[1];
          z = walk.from[2] + Math.sin(angle) * rz;
          mirrored = Math.sin(angle) * rx > 0;
          travelled = done * Math.PI * (rx + rz);
        } else {
          const k = Math.min(1, done);
          from.set(...walk.from);
          to.set(...walk.to);
          travelled = from.distanceTo(to) * k;
          // Leftward when the bearing falls along the way.
          mirrored = Math.atan2(to.x, -to.z) < Math.atan2(from.x, -from.z);
          from.lerp(to, k);
          ({ x, y, z } = from);
          // They come out of the dusk and go back into it, never popping.
          shown = done >= 1 ? 0 : Math.min(1, done * 8, (1 - done) * 8);
        }
        const shrink = walk.radius / Math.hypot(x, y, z);
        place[n * 3] = EYE[0] + x * shrink;
        place[n * 3 + 1] = EYE[1] + y * shrink;
        place[n * 3 + 2] = EYE[2] + z * shrink;
        const [u, v, w, h] = figure.rect;
        size[n * 2] = ((figure.metres * w) / h) * scale;
        size[n * 2 + 1] = figure.metres * scale;
        const frame = Math.floor((travelled / 1.3) * figure.frames) % figure.frames;
        cell[n * 4] = (u + frame * w) / manifest.atlas.width;
        cell[n * 4 + 1] = v / manifest.atlas.height;
        cell[n * 4 + 2] = w / manifest.atlas.width;
        cell[n * 4 + 3] = h / manifest.atlas.height;
        what[n * 4] = FIGURE;
        what[n * 4 + 2] = shown;
        what[n * 4 + 3] = mirrored ? 1 : 0;
      });
      for (const attribute of attributes) attribute.needsUpdate = true;

      const since = time - uniforms.start.value;
      geometry.instanceCount =
        since > -RISES - 0.2 && since < (BURSTS.length - 1) * BETWEEN + BURNS ? count : idle;
      flare.set(0, 0, 0, 0);
      let total = 0;
      for (let k = 0; k < BURSTS.length; k++) {
        const t = since - k * BETWEEN;
        if (t < 0 || t > BURNS) continue;
        // Rises over a third of a second and dies away to nothing: one soft change a second at most.
        const glow =
          Math.min(1, t / 0.35) ** 2 *
          Math.exp(-Math.max(0, t - 0.35) * 1.6) *
          Math.min(1, (BURNS - t) * 2) *
          BURSTS[k]![2];
        const colour = COLOURS[k % COLOURS.length]!;
        flare.x += colour[0] * glow;
        flare.y += colour[1] * glow;
        flare.z += colour[2] * glow;
        total += glow;
      }
      // The mean colour and how strong: overlapping bursts mix their light instead of doubling it.
      if (total > 0)
        flare.set(flare.x / total, flare.y / total, flare.z / total, Math.min(0.7, total * 0.7));
    },
  };
}

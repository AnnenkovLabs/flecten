// What the drops leave: wet splashes on the wall, the deck and the snow, each its own shape, running down
// the wall and soaking in. All in one draw.
import { type Color, DoubleSide, Mesh, ShaderMaterial, Vector3 } from "three";
import { FINISH } from "../../room/glsl";
import { quads } from "./instances";
import { LIGHT, LIGHT_GLSL } from "./light";
import { noiseTexture } from "./noise";
import type { Surface } from "./stage";
import { WALL } from "./stage-look";

/** The great splashes and the small spots each keep their own places, so spots never push a splash out. */
const BIG = 56;
const SMALL = 48;
const COUNT = BIG + SMALL;
const GREAT = 0.1;
/** Which silhouettes a great one and a small one take in turn: burst, streak, blot, run, spray, twins. */
const GREAT_SHAPES = [0, 1, 3, 5, 2, 0, 1, 4] as const;
const SMALL_SHAPES = [2, 4, 1] as const;
const RUN = 3;
/** A paper lantern takes no more than this. */
const ON_PAPER = 0.07;
/** Seconds until one has soaked in. */
export const SOAK = 6;

export interface Stains {
  object: Mesh;
  /** `way` is how the drop came, `size` the radius of the body of the splash in metres. */
  add(
    at: Vector3,
    normal: Vector3,
    surface: Surface,
    way: Vector3,
    size: number,
    tone: Color,
  ): void;
  update(dt: number): void;
  clear(): void;
}

export function createStains(): Stains {
  const { geometry, data } = quads(COUNT, {
    centre: 3,
    across: 3,
    along: 3,
    tone: 3,
    look: 4,
    /** The way of the stroke in the card's own frame, and whether it is mirrored. */
    lie: 2,
  });
  const clock = { value: 0 };
  const material = new ShaderMaterial({
    uniforms: { ...LIGHT, clock, noise: { value: noiseTexture() } },
    transparent: true,
    depthWrite: false,
    side: DoubleSide,
    polygonOffset: true,
    polygonOffsetFactor: -2,
    vertexShader: /* glsl */ `
      attribute vec3 centre, across, along, tone;
      attribute vec4 look;
      attribute vec2 lie;
      uniform float clock;
      varying vec3 vTone, vWorld, vNormal;
      varying vec2 vP;
      varying float vAge, vSeed, vShape;
      varying vec3 vLie;
      void main() {
        vAge = clock - look.x;
        vSeed = look.z;
        vShape = look.w;
        vLie = vec3(cos(lie.x), sin(lie.x), lie.y);
        vTone = tone;
        // Lands with a small overshoot.
        float grow = 1.0 - exp(-vAge * 26.0) * cos(vAge * 22.0);
        // The quad reaches further down where the drips will run.
        vec2 p = position.xy * 1.4;
        if (position.y < 0.0 && abs(look.w - ${RUN}.0) < 0.5) p.y *= 2.6;
        vP = p;
        // One that has soaked in takes no pixels.
        float size = vAge < ${SOAK.toFixed(1)} && look.x >= 0.0 ? look.y : 0.0;
        vec3 at = centre + (across * p.x + along * p.y) * size * (0.55 + 0.45 * grow);
        vWorld = at;
        vNormal = normalize(cross(across, along));
        gl_Position = projectionMatrix * viewMatrix * vec4(at, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D noise;
      varying vec3 vTone, vWorld, vNormal;
      varying vec2 vP;
      varying float vAge, vSeed, vShape;
      varying vec3 vLie;
      ${LIGHT_GLSL}

      float luck(float i, float salt) {
        return fract(vSeed * salt + i * 0.618);
      }
      float dot_(vec2 p, vec2 c, float r) {
        return r - distance(p, c);
      }

      /** How deep p lies inside the splash; r is p turned along the stroke. */
      float splat(vec2 p, vec2 r) {
        float turn = atan(r.y, r.x + 1e-5) / 6.2831853;
        float wob = texture2D(noise, p * 0.2 + vSeed * 11.0).g - 0.5;
        float lobe = texture2D(noise, vec2(turn + vSeed, vSeed * 7.3)).g;
        float inside = -1.0;
        if (vShape < 0.5) {
          // A burst: a heavy lobed body, long fingers and drops flung off.
          float spike = texture2D(noise, vec2(turn * 2.0 + vSeed * 3.0, vSeed * 5.1)).g;
          inside = min(0.34 + lobe * 0.44 + pow(spike, 4.0) * 0.75 + wob * 0.4, 1.32) - length(p);
          for (int i = 0; i < 7; i++) {
            float a = luck(float(i), 17.0) * 6.2831853;
            float far = 0.82 + luck(float(i), 5.0) * 0.45;
            vec2 c = vec2(cos(a), sin(a));
            float size = 0.035 + luck(float(i), 3.0) * 0.11;
            inside = max(inside, dot_(p, c * far, size));
            if (i < 4) {
              float on = clamp(dot(p, c), 0.0, far);
              inside = max(inside, dot_(p, c * on, size * 0.5 * (1.0 - on / far * 0.6)));
            }
          }
        } else if (vShape < 1.5) {
          // A streak: a round head and a long tail the way the blade went, beads flying on ahead.
          float t = clamp((r.x + 0.5) / 1.7, 0.0, 1.0);
          float half_ = mix(0.36, 0.035, t) * (1.0 + wob * 0.9);
          inside = r.x < -0.5 ? 0.36 * (1.0 + wob * 0.9) - length(r - vec2(-0.5, 0.0)) : min(half_ - abs(r.y + wob * 0.3 * t), 1.15 - r.x);
          for (int i = 0; i < 5; i++) {
            vec2 c = vec2(0.45 + 0.21 * float(i), (luck(float(i), 13.0) - 0.5) * 0.55);
            inside = max(inside, (0.11 - 0.014 * float(i)) * (0.5 + luck(float(i), 7.0)) - length((r - c) * vec2(0.55, 1.0)));
          }
        } else if (vShape < 2.5) {
          // A round blot with a halo of dots.
          inside = 0.52 + wob * 0.12 + (lobe - 0.5) * 0.1 - length(p);
          for (int i = 0; i < 11; i++) {
            float a = (float(i) + luck(float(i), 9.0) * 0.7) / 11.0 * 6.2831853;
            float far = 0.76 + luck(float(i), 5.0) * 0.4;
            inside = max(inside, dot_(p, vec2(cos(a), sin(a)) * far, 0.03 + luck(float(i), 3.0) * 0.07));
          }
        } else if (vShape < 3.5) {
          // A heavy gout high up that runs down in long drips.
          inside = 0.46 + lobe * 0.24 + wob * 0.3 - length((p - vec2(0.0, 0.12)) * vec2(0.78, 1.3));
          for (int i = 0; i < 4; i++) {
            float x = (luck(float(i), 29.0) - 0.5) * 1.0;
            float len = (0.9 + luck(float(i), 11.0) * 2.3) * (1.0 - exp(-vAge * (0.3 + luck(float(i), 7.0) * 0.7)));
            float w = 0.05 + luck(float(i), 3.0) * 0.07;
            float shift = x + (texture2D(noise, vec2(vSeed + float(i) * 0.37, p.y * 0.05)).g - 0.5) * 0.08;
            if (p.y < 0.0 && p.y > -len) inside = max(inside, w * (1.0 - 0.4 * min(1.0, -p.y / max(len, 0.01))) - abs(p.x - shift));
            if (len > 0.02) inside = max(inside, dot_(p, vec2(shift, -len), w * 1.3));
          }
        } else if (vShape < 4.5) {
          // A fine spray fanned out along the stroke.
          vec4 cells = texture2D(noise, r * vec2(0.3, 0.46) + vSeed * 5.0);
          float fan = 1.3 - length((r - vec2(0.15, 0.0)) * vec2(0.85, 0.9 + 0.7 * smoothstep(0.6, -0.9, r.x)));
          inside = min(cells.a * 0.42 - cells.b * 0.9 + 0.03, fan);
          inside = max(inside, 0.22 + wob * 0.2 - length(r - vec2(-0.55, 0.0)));
        } else {
          // Two blots run together.
          float a = 0.5 + wob * 0.24 - length(r - vec2(-0.48, -0.1));
          float b = 0.34 + (lobe - 0.5) * 0.3 + wob * 0.2 - length(r - vec2(0.6, 0.2));
          float on = clamp((r.x + 0.48) / 1.08, 0.0, 1.0);
          inside = max(max(a, b), 0.1 + wob * 0.12 - length(r - vec2(-0.48 + 1.08 * on, -0.1 + 0.3 * on)));
          for (int i = 0; i < 5; i++) {
            float turned = luck(float(i), 19.0) * 6.2831853;
            inside = max(inside, dot_(r, vec2(cos(turned) * 1.1, sin(turned) * 0.85), 0.04 + luck(float(i), 3.0) * 0.08));
          }
        }
        return inside;
      }

      void main() {
        vec2 p = vec2(vP.x * vLie.z, vP.y);
        vec2 r = vec2(vLie.x * vP.x + vLie.y * vP.y, (vLie.x * vP.y - vLie.y * vP.x) * vLie.z);
        float inside = splat(p, r);
        float soak = smoothstep(2.0, ${SOAK.toFixed(1)}, vAge);
        float alpha = smoothstep(-0.015, 0.015, inside) * (1.0 - soak);
        if (alpha <= 0.004) discard;
        // Fresh it is glossy and bright; drying it goes dull and dark.
        float wet = exp(-max(vAge - 0.2, 0.0) * 1.2);
        vec4 grain = texture2D(noise, p * 0.3 + vSeed * 3.0);
        // Thick in the middle and along the edge where the juice gathers, thin and clear between.
        float body = smoothstep(0.0, 0.3, inside);
        float edge = smoothstep(0.09, 0.0, inside);
        vec3 col = vTone * (0.68 + 0.3 * grain.g) * (1.0 - 0.3 * edge) * (1.0 + 0.35 * smoothstep(0.7, 0.95, dot(vTone, vec3(0.3, 0.6, 0.1))));
        vec3 light = vec3(0.42, 0.38, 0.44) + lanterns(vWorld, vNormal) * 0.6;
        col *= light + 0.08;
        // It stands off the wood like a film of liquid: a normal from how thick it is, and a glassy shine.
        float thick = smoothstep(0.0, 0.16, inside) + (grain.g - 0.5) * 0.7 * body;
        vec3 bent = normalize(vec3(-dFdx(thick), -dFdy(thick), length(vec2(dFdx(vP.x), dFdy(vP.x))) * 2.6));
        float shine = pow(max(dot(bent, normalize(vec3(-0.35, 0.65, 0.68))), 0.0), 26.0);
        col *= 1.0 - 0.28 * max(-bent.y, 0.0);
        // Old ones step back into the wood, so that what still flies reads first.
        col *= mix(0.55, 1.0, wet);
        col += vec3(1.0, 0.92, 0.82) * shine * (0.04 + 0.8 * wet * wet);
        col += vec3(1.0, 0.72, 0.25) * gold * smoothstep(0.62, 0.8, grain.r) * step(0.5, fract(time * 1.3 + grain.g * 5.0));
        col = mix(col, vec3(0.6, 0.8, 1.0), frost * 0.35);
        // Pale juices are thinner to look through than dark ones.
        float clear = 1.0 - 0.18 * smoothstep(0.35, 0.8, dot(vTone, vec3(0.3, 0.6, 0.1)));
        gl_FragColor = vec4(col, alpha * (0.87 + 0.11 * body) * clear * mix(0.55, 0.9, wet));
        ${FINISH}
      }`,
  });
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  object.renderOrder = 1;

  let great = 0;
  let spot = 0;
  const normalised = new Vector3();
  const across = new Vector3();
  const along = new Vector3();
  const centre = new Vector3();
  const up = new Vector3(0, 1, 0);
  geometry.instanceCount = COUNT;
  data.look.array.fill(-SOAK * 2);

  return {
    object,
    add(at, normal, surface, way, size, tone) {
      const great_ = size >= GREAT;
      const i = great_ ? great % BIG : BIG + (spot % SMALL);
      let shape: number = great_
        ? GREAT_SHAPES[great++ % GREAT_SHAPES.length]!
        : SMALL_SHAPES[spot++ % SMALL_SHAPES.length]!;
      const wall = surface !== "floor";
      // Nothing runs down a floor or round a lantern.
      if (shape === RUN && surface !== "wall") shape = 2;
      if (surface === "lantern") size = Math.min(size, ON_PAPER);
      if (wall) {
        along.copy(up).addScaledVector(normal, -normal.y).normalize();
        across.crossVectors(along, normal).normalize();
      } else {
        along.copy(way).setY(0);
        if (along.lengthSq() < 1e-4) along.set(0, 0, -1);
        along.normalize();
        across.crossVectors(along, normalised.copy(normal)).normalize();
      }
      // A flat card on a round thing has to stand off it by its sag, or its sides sink in.
      const round = surface === "wall" ? WALL : surface === "lantern" ? 0.17 : Infinity;
      centre
        .copy(at)
        .addScaledVector(normal, (size * size * 1.4) / (2 * round) + 0.006 + (i % 8) * 0.0004);
      data.centre.setXYZ(i, centre.x, centre.y, centre.z);
      data.across.setXYZ(i, across.x, across.y, across.z);
      data.along.setXYZ(i, along.x, along.y, along.z);
      data.tone.setXYZ(i, tone.r, tone.g, tone.b);
      const seed = (i * 0.123 + clock.value * 7.7) % 1;
      data.look.setXYZW(i, clock.value, size, seed, shape);
      // The stroke as it lies on the surface; one that came head on takes any turn.
      const x = way.dot(across);
      const y = way.dot(along);
      data.lie.setXY(
        i,
        Math.hypot(x, y) > 0.4 ? Math.atan2(y, x) : seed * 40,
        (seed * 31) % 1 < 0.5 ? -1 : 1,
      );
      for (const attribute of Object.values(data)) {
        attribute.addUpdateRange(i * attribute.itemSize, attribute.itemSize);
        attribute.needsUpdate = true;
      }
    },
    update(dt) {
      clock.value += dt;
    },
    clear() {
      great = spot = 0;
      data.look.array.fill(-SOAK * 2);
      data.look.clearUpdateRanges();
      data.look.needsUpdate = true;
      clock.value = 0;
    },
  };
}

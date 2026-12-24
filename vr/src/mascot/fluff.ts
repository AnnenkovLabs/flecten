/** A puff of loose wool where a blow lands: little soft tufts that puff out and drift down. One draw call. */
import { BufferAttribute, BufferGeometry, Color, Points, ShaderMaterial, Vector3 } from "three";
import { seeded } from "../room/geometry";

const EACH = 14;
const LIFE = 1.3;

export interface Fluff {
  points: Points;
  /** Both in the parent's space. `side` keeps one burst per cushion. */
  burst(side: 0 | 1, at: Vector3, outward: Vector3): void;
  update(dt: number): void;
}

export function createFluff(color: number): Fluff {
  const random = seeded(17);
  const geometry = new BufferGeometry();
  const spread = new Float32Array(EACH * 2 * 3);
  const which = new Float32Array(EACH * 2);
  for (let i = 0; i < EACH * 2; i++) {
    spread.set([random() * 2 - 1, random() * 2 - 1, random() * 2 - 1], i * 3);
    which[i] = i < EACH ? 0 : 1;
  }
  geometry.setAttribute("position", new BufferAttribute(spread, 3));
  geometry.setAttribute("burst", new BufferAttribute(which, 1));
  const from = [new Vector3(), new Vector3()];
  const toward = [new Vector3(), new Vector3()];
  const age = [LIFE, LIFE];
  const points = new Points(
    geometry,
    new ShaderMaterial({
      uniforms: {
        from: { value: from },
        toward: { value: toward },
        age: { value: age },
        tone: { value: new Color(color) },
      },
      transparent: true,
      depthWrite: false,
      vertexShader: /* glsl */ `
      attribute float burst;
      uniform vec3 from[2], toward[2];
      uniform float age[2];
      varying float fade, turn;
      void main() {
        int k = int(burst);
        float t = age[k];
        // Thrown out, braked by the air, then sinking.
        vec3 p = from[k] + (toward[k] * 0.6 + position * 0.6) * (1.0 - exp(-5.0 * t)) * 0.11;
        p.x += 0.012 * sin(t * 5.0 + position.y * 6.0) * t;
        p.y -= 0.06 * t * t;
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = t < ${LIFE.toFixed(1)} ? (0.015 + 0.006 * position.z) * projectionMatrix[1][1] * 500.0 / -view.z : 0.0;
        fade = 0.62 * (1.0 - smoothstep(0.45, ${LIFE.toFixed(1)}, t));
        turn = position.x * 6.0 + t * position.y * 2.5;
      }`,
      fragmentShader: /* glsl */ `
      uniform vec3 tone;
      varying float fade, turn;
      void main() {
        vec2 p = gl_PointCoord - 0.5;
        p = mat2(cos(turn), -sin(turn), sin(turn), cos(turn)) * p;
        // A wisp of wool: soft all through, its edge uneven.
        float around = atan(p.y, p.x);
        float edge = 0.38 + 0.05 * sin(around * 3.0 + turn) + 0.04 * sin(around * 7.0 - turn);
        float a = (1.0 - smoothstep(edge * 0.15, edge, length(p * vec2(0.85, 1.2)))) * fade * 0.8;
        if (a < 0.02) discard;
        gl_FragColor = vec4(mix(tone, vec3(1.0), 0.12), a);
        #include <colorspace_fragment>
      }`,
    }),
  );
  points.frustumCulled = false;
  points.visible = false;
  return {
    points,
    burst(side, at, outward) {
      from[side]!.copy(at);
      toward[side]!.copy(outward);
      age[side] = 0;
      points.visible = true;
    },
    update(dt) {
      if (!points.visible) return;
      for (let i = 0; i < 2; i++) age[i] = Math.min(LIFE, age[i]! + dt);
      points.visible = age[0]! < LIFE || age[1]! < LIFE;
    },
  };
}

import {
  type Box3,
  BufferAttribute,
  BufferGeometry,
  Color,
  CustomBlending,
  DoubleSide,
  type Matrix4,
  Mesh,
  OneFactor,
  OneMinusSrcAlphaFactor,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";

const FADE = 0.1;
/** Half widths as angles from the eye, so both look the same at any distance: about 6 px and 20 px. */
const LINE = 0.0028;
const DOT = 0.0102;

/** Two hands, each with a laser and a finger. */
const LIT = 4;

const VERTEX = /* glsl */ `
  attribute float slot;
  attribute float kind;
  uniform vec3 from[2];
  uniform vec3 to[2];
  uniform vec3 face[2];
  uniform vec3 state[2];
  uniform vec3 litAt[${LIT}];
  uniform vec3 litRight[${LIT}];
  uniform vec3 litUp[${LIT}];
  varying vec2 at;
  varying vec2 size;
  varying vec4 look;
  void main() {
    int i = int(slot);
    at = position.xy;
    if (kind > 1.5) {
      // The light on a button; an unused one has no size and draws nothing.
      size = vec2(length(litRight[i]), length(litUp[i]));
      at *= size;
      look = vec4(0.0, 0.0, 0.0, kind);
      vec3 p = litAt[i] + litRight[i] * position.x + litUp[i] * position.y;
      gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
      return;
    }
    vec3 s = state[i];
    look = vec4(s, kind);
    vec3 end = to[i];
    if (kind > 0.5) {
      vec3 n = face[i];
      vec3 a = normalize(cross(abs(n.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0), n));
      float r = distance(cameraPosition, end) * ${DOT} * (1.0 - 0.28 * s.z) * step(0.5, s.y);
      vec3 p = end + n * 0.0016 + (a * position.x + cross(n, a) * position.y) * r;
      gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
      return;
    }
    vec3 near = (viewMatrix * vec4(from[i], 1.0)).xyz;
    vec3 far = (viewMatrix * vec4(end, 1.0)).xyz;
    at.y = position.y * 0.5 + 0.5;
    vec3 p = mix(near, far, at.y);
    p += normalize(cross(far - near, p)) * position.x * length(p) * ${LINE};
    gl_Position = projectionMatrix * vec4(p, 1.0);
  }
`;

const FRAGMENT = /* glsl */ `
  uniform vec3 cream;
  uniform vec3 amber;
  varying vec2 at;
  varying vec2 size;
  varying vec4 look;
  void main() {
    float level = look.x;
    float aimed = look.y;
    float press = look.z;
    if (look.w > 1.5) {
      const float ROUND = 0.006;
      vec2 q = abs(at) - size + ROUND;
      float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - ROUND;
      float fill = smoothstep(0.0006, -0.0006, d);
      float rim = exp(-pow((d + 0.0008) / 0.0011, 2.0));
      gl_FragColor = vec4(amber * fill * 0.09 + cream * rim * 0.55, 0.0);
    } else if (look.w > 0.5) {
      float r = length(at);
      float core = smoothstep(0.46, 0.3, r);
      // A dusky ring keeps the dot readable on cream and amber wool.
      float ring = smoothstep(0.34, 0.46, r) * smoothstep(0.7, 0.54, r);
      float halo = pow(max(0.0, 1.0 - r), 2.0) * (0.55 + 0.5 * press);
      vec3 c = cream * core * (1.0 + 0.6 * press) + amber * halo * (1.0 - core);
      gl_FragColor = vec4(c, max(core, ring * 0.45)) * level;
    } else {
      float across = exp(-at.x * at.x * 4.5);
      float t = at.y;
      float along = aimed > 0.5
        ? mix(0.3, 1.0, smoothstep(0.0, 0.7, t)) * smoothstep(0.0, 0.06, t)
        : 0.5 * pow(1.0 - t, 1.4) * smoothstep(0.0, 0.12, t);
      float k = across * along * level * (1.0 + 0.25 * press);
      gl_FragColor = vec4(mix(amber, cream, across * across * (0.4 + 0.5 * t)) * k, k * 0.65);
    }
    ${FINISH}
  }
`;

export interface Beam {
  from: Vector3;
  to: Vector3;
  /** Which way the surface under the dot faces. */
  normal: Vector3;
}

export interface Laser {
  object: Mesh;
  beams: readonly [Beam, Beam];
  /** `aimed` ends in a dot on `to`; without it the line fades out on its way there. */
  set(side: 0 | 1, on: boolean, aimed: boolean, squeeze: number, dt: number): void;
  /** Puts out the lights on the buttons; once a frame, before `light`. */
  dark(): void;
  /** Lays a warm light on the front of a flat button for this frame. */
  light(box: Box3, world: Matrix4): void;
}

/** Both threads, their dots and the lit buttons are one draw call. */
export function createLaser(): Laser {
  const beam = (): Beam => ({
    from: new Vector3(),
    to: new Vector3(),
    normal: new Vector3(0, 0, 1),
  });
  const beams: [Beam, Beam] = [beam(), beam()];
  const state = [new Vector3(), new Vector3()];
  const vectors = () => Array.from({ length: LIT }, () => new Vector3());
  const [litAt, litRight, litUp] = [vectors(), vectors(), vectors()];
  let lit = 0;
  const position: number[] = [];
  const slot: number[] = [];
  const kind: number[] = [];
  const index: number[] = [];
  const quad = (of: number, what: number) => {
    const first = slot.length;
    for (const [x, y] of [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ]) {
      position.push(x!, y!, 0);
      slot.push(of);
      kind.push(what);
    }
    index.push(first, first + 1, first + 2, first, first + 2, first + 3);
  };
  // The lights first, so the threads and dots lie over them.
  for (let i = 0; i < LIT; i++) quad(i, 2);
  for (const side of [0, 1]) {
    quad(side, 0);
    quad(side, 1);
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("slot", new BufferAttribute(new Float32Array(slot), 1));
  geometry.setAttribute("kind", new BufferAttribute(new Float32Array(kind), 1));
  geometry.setIndex(index);
  const material = new ShaderMaterial({
    // Premultiplied: with no alpha it only adds light, with alpha it also holds against snow and cream wool.
    transparent: true,
    depthWrite: false,
    blending: CustomBlending,
    blendSrc: OneFactor,
    blendDst: OneMinusSrcAlphaFactor,
    side: DoubleSide,
    uniforms: {
      cream: { value: new Color(0xfff0d6) },
      amber: { value: new Color(0xf0a44e) },
      from: { value: beams.map((one) => one.from) },
      to: { value: beams.map((one) => one.to) },
      face: { value: beams.map((one) => one.normal) },
      state: { value: state },
      litAt: { value: litAt },
      litRight: { value: litRight },
      litUp: { value: litUp },
    },
    vertexShader: VERTEX,
    fragmentShader: FRAGMENT,
  });
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  object.renderOrder = 30;
  object.visible = false;
  const show = () => (object.visible = lit > 0 || state[0]!.x > 0 || state[1]!.x > 0);
  return {
    object,
    beams,
    set(side, on, aimed, squeeze, dt) {
      const one = state[side]!;
      one.x = Math.min(1, Math.max(0, one.x + (on ? dt : -dt) / FADE));
      one.y = aimed ? 1 : 0;
      one.z = squeeze;
      show();
    },
    dark() {
      lit = 0;
      for (let i = 0; i < LIT; i++) {
        litRight[i]!.set(0, 0, 0);
        litUp[i]!.set(0, 0, 0);
      }
    },
    light(box, world) {
      if (lit === LIT) return;
      litAt[lit]!.set(
        (box.min.x + box.max.x) / 2,
        (box.min.y + box.max.y) / 2,
        box.max.z + 0.0007,
      ).applyMatrix4(world);
      litRight[lit]!.setFromMatrixColumn(world, 0).multiplyScalar((box.max.x - box.min.x) / 2);
      litUp[lit]!.setFromMatrixColumn(world, 1).multiplyScalar((box.max.y - box.min.y) / 2);
      lit++;
      show();
    },
  };
}

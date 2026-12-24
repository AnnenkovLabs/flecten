// What flies off a touch: steel sparks, chips that bounce on the ice, puffs of snow, all in one draw,
// and the glowing scratches an edge leaves on the ground, in another.
import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  type Color,
  CustomBlending,
  DoubleSide,
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedMesh,
  Matrix4,
  OneFactor,
  OneMinusSrcAlphaFactor,
  PlaneGeometry,
  Points,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";

const COUNT = 448;
const MARKS = 96;
/** Seconds a scratch glows, and the longest any particle lasts. */
const GLOW = 1.5;
const KINDS = { spark: 0, flash: 1, chip: 2, puff: 3 } as const;
export type Speck = keyof typeof KINDS;

export interface Debris {
  object: Group;
  /** `size` in metres; `floor` is the height a chip bounces on. */
  emit(
    kind: Speck,
    at: Vector3,
    vx: number,
    vy: number,
    vz: number,
    tone: Color,
    size: number,
    floor?: number,
  ): void;
  scratch(from: Vector3, to: Vector3): void;
  update(dt: number): void;
  clear(): void;
}

function specks(time: { value: number }) {
  const geometry = new BufferGeometry();
  const attribute = (size: number): BufferAttribute =>
    new BufferAttribute(new Float32Array(COUNT * size), size).setUsage(DynamicDrawUsage);
  const start = attribute(3);
  const velocity = attribute(3);
  const born = attribute(4);
  const tone = attribute(3);
  for (let i = 0; i < COUNT; i++) born.setX(i, -10);
  geometry.setAttribute("position", start);
  geometry.setAttribute("velocity", velocity);
  geometry.setAttribute("born", born);
  geometry.setAttribute("tone", tone);
  const material = new ShaderMaterial({
    uniforms: { time },
    transparent: true,
    depthWrite: false,
    // Premultiplied: light adds itself with no cover, chips and snow cover what is behind.
    blending: CustomBlending,
    blendSrc: OneFactor,
    blendDst: OneMinusSrcAlphaFactor,
    vertexShader: /* glsl */ `
      attribute vec3 velocity, tone;
      attribute vec4 born;
      uniform float time;
      varying vec3 vTone;
      varying vec2 vWay;
      varying float vAge, vKind, vSeed, vTurn, vLeft, vNear;
      void main() {
        float age = time - born.x;
        vKind = born.y;
        vSeed = fract(velocity.x * 37.0 + velocity.z * 11.0 + born.x * 7.0);
        vTone = tone;
        vAge = age;
        vTurn = 0.0;
        float near = 1.0;
        vWay = vec2(1.0, 0.0);
        float life, size = born.z;
        vec3 p = position, now = velocity;
        if (vKind < 0.5) {
          life = 0.28 + 0.34 * vSeed;
          float drag = exp(-4.0 * age);
          p += velocity * (1.0 - drag) / 4.0;
          p.y -= 2.5 * age * age;
          now = velocity * drag - vec3(0.0, 5.0 * age, 0.0);
          size *= 1.0 - 0.6 * age / life;
        } else if (vKind < 1.5) {
          life = 0.16;
        } else if (vKind < 2.5) {
          // A chip falls, bounces once with a third of its speed and lies where it stops.
          life = 1.4;
          float high = max(0.0, position.y - born.w);
          float down = (velocity.y + sqrt(velocity.y * velocity.y + 19.6 * high)) / 9.8;
          float up = (9.8 * down - velocity.y) * 0.35;
          float after = max(0.0, age - down), hop = 2.0 * up / 9.8;
          float run = min(age, down) + 0.45 * (1.0 - exp(-4.0 * after)) / 4.0;
          p.xz += velocity.xz * run;
          if (age < down) p.y += velocity.y * age - 4.9 * age * age;
          else p.y = born.w + max(0.0, up * after - 4.9 * after * after);
          vTurn = vSeed * 6.3 + min(age, down + hop) * (vSeed - 0.5) * 30.0;
        } else {
          life = 0.45 + 0.35 * vSeed;
          p += velocity * (1.0 - exp(-4.0 * age)) / 4.0;
          p.y += 0.03 * age - 0.25 * age * age;
          size *= 0.55 + 1.6 * sqrt(max(age, 0.0));
          // Thinner right before the eyes, so that it never blinds.
          near = smoothstep(0.15, 0.8, -(modelViewMatrix * vec4(p, 1.0)).z);
          vTurn = vSeed * 6.3;
        }
        vLeft = 1.0 - age / life;
        vNear = near;
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        if (vKind < 0.5) {
          vec4 tail = projectionMatrix * modelViewMatrix * vec4(p - now * 0.03, 1.0);
          vec2 way = gl_Position.xy / gl_Position.w - tail.xy / tail.w;
          if (dot(way, way) > 1e-8) vWay = normalize(way);
        }
        if (age < 0.0 || vLeft <= 0.0) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = size * projectionMatrix[1][1] * 460.0 / max(0.05, -view.z);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone;
      varying vec2 vWay;
      varying float vAge, vKind, vSeed, vTurn, vLeft, vNear;
      void main() {
        vec2 q = vec2(gl_PointCoord.x - 0.5, 0.5 - gl_PointCoord.y);
        vec3 col = vTone;
        float a, cover = 0.0;
        if (vKind < 0.5) {
          // A streak along its flight: white hot, then the colour of cooling steel.
          vec2 s = vec2(dot(q, vWay), dot(q, vec2(-vWay.y, vWay.x)));
          a = exp(-s.y * s.y * 380.0) * smoothstep(0.5, 0.15, abs(s.x)) * min(1.0, vLeft * 2.5);
          col = mix(vTone, vec3(1.0, 0.97, 0.9), smoothstep(0.75, 1.0, vLeft)) * 1.35;
        } else if (vKind < 1.5) {
          float star = max(0.0, 1.0 - 40.0 * abs(q.x * q.y) - 2.2 * length(q));
          a = (exp(-dot(q, q) * 70.0) + star * 0.6) * vLeft * vLeft;
          col *= 1.8;
        } else if (vKind < 2.5) {
          vec2 s = mat2(cos(vTurn), -sin(vTurn), sin(vTurn), cos(vTurn)) * q;
          a = step(abs(s.x) + abs(s.y) * (1.6 + vSeed), 0.44) * min(1.0, vLeft * 4.0);
          col *= 0.75 + 0.6 * step(0.0, s.y);
          cover = 1.0;
        } else {
          float edge = length(q) + 0.05 * sin(q.x * 19.0 + vTurn) * sin(q.y * 15.0 - vTurn);
          a = smoothstep(0.5, 0.06, edge) * 0.7 * vLeft;
          col *= 1.15 + 0.6 * q.y;
          cover = 1.0;
        }
        a *= vNear;
        if (a < 0.012) discard;
        gl_FragColor = vec4(col, 1.0);
        ${FINISH}
        gl_FragColor = vec4(gl_FragColor.rgb * a, a * cover);
      }`,
  });
  const object = new Points(geometry, material);
  object.frustumCulled = false;
  object.renderOrder = 2;
  return { object, start, velocity, born, tone };
}

function marks(time: { value: number }) {
  const geometry = new PlaneGeometry(1, 1).rotateX(-Math.PI / 2);
  const born = new InstancedBufferAttribute(new Float32Array(MARKS).fill(-10), 1).setUsage(
    DynamicDrawUsage,
  );
  geometry.setAttribute("born", born);
  const object = new InstancedMesh(
    geometry,
    new ShaderMaterial({
      uniforms: { time },
      transparent: true,
      depthWrite: false,
      side: DoubleSide,
      blending: AdditiveBlending,
      vertexShader: /* glsl */ `
        attribute float born;
        uniform float time;
        varying vec2 v;
        varying float vLeft;
        void main() {
          v = uv * 2.0 - 1.0;
          vLeft = 1.0 - (time - born) / ${GLOW.toFixed(2)};
          gl_Position = projectionMatrix * viewMatrix * modelMatrix * instanceMatrix * vec4(position, 1.0);
          if (vLeft <= 0.0) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        varying vec2 v;
        varying float vLeft;
        void main() {
          float across = abs(v.y);
          float ends = 1.0 - smoothstep(0.7, 1.0, abs(v.x));
          float hot = pow(max(vLeft, 0.0), 4.0);
          float core = exp(-across * across * 30.0);
          float halo = exp(-across * across * 4.0) * (1.0 - across);
          vec3 col = vec3(0.25, 0.6, 1.3) * (core + halo * 0.45) + vec3(1.1) * core * hot;
          gl_FragColor = vec4(col, ends * vLeft * vLeft);
          ${FINISH}
        }`,
    }),
    MARKS,
  );
  object.frustumCulled = false;
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  object.count = MARKS;
  return { object, born };
}

export function createDebris(): Debris {
  const time = { value: 0 };
  const speck = specks(time);
  const mark = marks(time);
  const object = new Group();
  object.add(speck.object, mark.object);
  const matrix = new Matrix4();
  const middle = new Vector3();
  const along = new Vector3();
  const across = new Vector3();
  const up = new Vector3();
  let next = 0;
  let line = 0;
  /** Until when there is anything to draw. */
  const until = { speck: 0, mark: 0 };

  const show = (): void => {
    speck.object.visible = time.value < until.speck;
    mark.object.visible = time.value < until.mark;
  };
  show();

  return {
    object,
    emit(kind, at, vx, vy, vz, colour, size, floor = 0) {
      speck.start.setXYZ(next, at.x, at.y, at.z);
      speck.velocity.setXYZ(next, vx, vy, vz);
      speck.born.setXYZW(next, time.value, KINDS[kind], size, floor + 0.006);
      speck.tone.setXYZ(next, colour.r, colour.g, colour.b);
      next = (next + 1) % COUNT;
      speck.start.needsUpdate =
        speck.velocity.needsUpdate =
        speck.born.needsUpdate =
        speck.tone.needsUpdate =
          true;
      until.speck = time.value + GLOW;
      show();
    },
    scratch(from, to) {
      middle.addVectors(from, to).multiplyScalar(0.5).y += 0.003;
      along.subVectors(to, from);
      // A little past both ends, so that the pieces of one stroke join.
      const long = along.length() + 0.02;
      across.crossVectors(along.normalize(), up.set(0, 1, 0)).normalize();
      up.crossVectors(across, along);
      matrix
        .makeBasis(along.multiplyScalar(long), up, across.multiplyScalar(0.055))
        .setPosition(middle);
      mark.object.setMatrixAt(line, matrix);
      mark.born.setX(line, time.value);
      line = (line + 1) % MARKS;
      mark.object.instanceMatrix.needsUpdate = mark.born.needsUpdate = true;
      until.mark = time.value + GLOW;
      show();
    },
    update(dt) {
      time.value += dt;
      show();
    },
    clear() {
      time.value += 5;
      show();
    },
  };
}

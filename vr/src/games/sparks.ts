// What a cut throws off: a white-hot slash along the plane, a flash, streaks of sparks and slow embers
// that bounce on the ice.
import {
  AdditiveBlending,
  Color,
  DoubleSide,
  DynamicDrawUsage,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  InstancedMesh,
  Matrix4,
  Mesh,
  PlaneGeometry,
  ShaderMaterial,
  Vector3,
} from "three";
import { FINISH } from "../room/glsl";
import { vivid } from "./arena/shared";

const COUNT = 768;
const SLASHES = 6;
/** A slash stands for two frames, then thins to a hair and is gone. */
const SLASH = 0.09;
const FULL = 2.5 / 72;

export interface Sparks {
  object: Group;
  /**
   * A cut at `at` running along `way`, facing `eyes`; `amount` 14 to 70 is how much it throws, `size` scales
   * the slash.
   */
  cut(at: Vector3, way: Vector3, eyes: Vector3, tone: Color, amount: number, size?: number): void;
  update(dt: number): void;
  clear(): void;
}

function particles() {
  const geometry = new InstancedBufferGeometry();
  const square = new PlaneGeometry(2, 2);
  geometry.setIndex(square.index);
  geometry.setAttribute("position", square.getAttribute("position"));
  const attribute = (size: number): InstancedBufferAttribute =>
    new InstancedBufferAttribute(new Float32Array(COUNT * size), size).setUsage(DynamicDrawUsage);
  const start = attribute(3);
  const velocity = attribute(3);
  /** Time of birth, 1 for an ember, and a number of its own. */
  const born = attribute(3);
  const tone = attribute(3);
  for (let i = 0; i < COUNT; i++) born.setX(i, -10);
  geometry.setAttribute("start", start);
  geometry.setAttribute("velocity", velocity);
  geometry.setAttribute("born", born);
  geometry.setAttribute("tone", tone);
  geometry.instanceCount = COUNT;
  const time = { value: 0 };
  const material = new ShaderMaterial({
    uniforms: { time },
    transparent: true,
    depthWrite: false,
    side: DoubleSide,
    blending: AdditiveBlending,
    vertexShader: /* glsl */ `
      attribute vec3 start, velocity, born, tone;
      uniform float time;
      varying vec3 vTone;
      varying vec2 vAt;
      void main() {
        float age = time - born.x;
        bool ember = born.y > 0.5;
        float life = ember ? 0.6 + 0.6 * born.z : 0.16 + 0.3 * born.z;
        float k = age / life;
        vec3 p, speed;
        if (!ember) {
          float drag = exp(-age * 5.0);
          p = start + velocity * (1.0 - drag) / 5.0;
          p.y -= 2.5 * age * age;
          speed = velocity * drag;
          speed.y -= 5.0 * age;
        } else {
          float held = exp(-age * 2.0);
          p = start + velocity * (1.0 - held) / 2.0;
          // It falls, hits the ice once at \`land\`, and hops.
          float land = (velocity.y + sqrt(velocity.y * velocity.y + 19.6 * max(start.y, 0.0))) / 9.8;
          float up = (9.8 * land - velocity.y) * 0.42;
          float after = age - land;
          p.y = age < land ? start.y + velocity.y * age - 4.9 * age * age : max(0.0, up * after - 4.9 * after * after);
          p.y += 0.008;
          speed = velocity * held;
          speed.y = age < land ? velocity.y - 9.8 * age : up - 9.8 * after;
        }
        float wide = ember ? 0.0065 : 0.0035;
        vec3 tail = speed * (ember ? 0.012 : 0.04);
        vec3 eye = cameraPosition - p;
        vec3 along = length(tail) > wide ? tail : vec3(0.0, wide, 0.0);
        vec3 axis = normalize(along);
        vec3 across = normalize(cross(axis, eye) + vec3(0.00001, 0.0, 0.0)) * wide;
        vec3 at = p + across * position.x + (position.y > 0.0 ? axis * wide : -along - axis * wide);
        vAt = position.xy;
        vec3 hot = mix(tone + 0.6, tone * 1.6, smoothstep(0.0, ember ? 0.15 : 0.2, k));
        // Not all at once over the cube, or the two halves parting are lost in white.
        float fade = (1.0 - smoothstep(0.55, 1.0, k)) * smoothstep(0.0, 0.06, age);
        vTone = hot * fade * (ember ? 0.75 + 0.25 * sin(age * 40.0 + born.z * 50.0) : 1.0);
        gl_Position = age >= 0.0 && k < 1.0 ? projectionMatrix * viewMatrix * vec4(at, 1.0) : vec4(2.0, 2.0, 2.0, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone;
      varying vec2 vAt;
      void main() {
        float a = max(0.0, 1.0 - dot(vAt, vAt));
        gl_FragColor = vec4(vTone * a, 1.0);
        ${FINISH}
      }`,
  });
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  return { object, start, velocity, born, tone, time };
}

/** The slashes: a needle of white light with the colour round it, and a flash where it began. */
function slashes(): InstancedMesh {
  const mesh = new InstancedMesh(
    new PlaneGeometry(1, 1),
    new ShaderMaterial({
      transparent: true,
      // Over the cube it opens.
      depthTest: false,
      depthWrite: false,
      side: DoubleSide,
      blending: AdditiveBlending,
      vertexShader: /* glsl */ `
        varying vec2 v;
        varying vec3 vTone;
        void main() {
          v = uv * 2.0 - 1.0;
          vTone = instanceColor;
          gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        varying vec2 v;
        varying vec3 vTone;
        void main() {
          // 1.2 by 0.15 metres.
          float along = max(0.0, 1.0 - v.x * v.x);
          float core = exp(-abs(v.y) * 7.0 / max(along, 0.05)) * along;
          float soft = max(0.0, 1.0 - abs(v.y));
          vec2 q = v * vec2(0.6, 0.075) / 0.075;
          float burst = max(0.0, 1.0 - length(q));
          vec3 c = vec3(2.4, 2.3, 2.2) * (core + burst * burst * 0.4) + vTone * (soft * soft * soft * along * 0.5 + burst * burst * 0.6);
          gl_FragColor = vec4(c, 1.0);
          ${FINISH}
        }`,
    }),
    SLASHES,
  );
  mesh.frustumCulled = false;
  mesh.instanceMatrix.setUsage(DynamicDrawUsage);
  mesh.count = 0;
  return mesh;
}

export function createSparks(): Sparks {
  const bits = particles();
  const lines = slashes();
  const flashes = Array.from({ length: SLASHES }, () => ({
    age: SLASH,
    at: new Vector3(),
    x: new Vector3(),
    y: new Vector3(),
    z: new Vector3(),
    tone: new Vector3(),
    size: 1,
  }));
  const object = new Group();
  object.add(bits.object, lines);
  const matrix = new Matrix4();
  const along = new Vector3();
  const across = new Vector3();
  const normal = new Vector3();
  const size = new Vector3();
  const light = new Color();
  let next = 0;
  let line = 0;

  const draw = (dt: number): void => {
    let n = 0;
    for (const flash of flashes) {
      if (flash.age >= SLASH) continue;
      flash.age += dt;
      if (flash.age >= SLASH) continue;
      const thin = 1 - Math.max(0, flash.age - FULL) / (SLASH - FULL);
      matrix.makeBasis(flash.x, flash.y, flash.z).setPosition(flash.at);
      const wide = 0.15 * flash.size * (0.08 + 0.92 * thin * thin);
      matrix.scale(size.set(1.2 * flash.size, wide, 1));
      lines.setMatrixAt(n, matrix);
      lines.setColorAt(n++, light.setRGB(flash.tone.x, flash.tone.y, flash.tone.z));
    }
    lines.count = n;
    lines.instanceMatrix.needsUpdate = true;
    if (lines.instanceColor) lines.instanceColor.needsUpdate = true;
  };
  // Made once, so that the shader knows it has colours from the start.
  lines.setColorAt(0, light);

  return {
    object,
    cut(at, way, eyes, colour, amount, big = 1) {
      normal.subVectors(eyes, at).normalize();
      along.copy(way).addScaledVector(normal, -way.dot(normal)).normalize();
      across.crossVectors(normal, along);
      vivid(colour, light);
      const flash = flashes[line++ % SLASHES]!;
      flash.age = 0;
      flash.size = big;
      flash.at.copy(at).addScaledVector(normal, 0.24);
      flash.x.copy(along);
      flash.y.copy(across);
      flash.z.copy(normal);
      flash.tone.set(light.r, light.g, light.b);
      const streaks = amount * 3;
      const embers = Math.round(amount * 0.75);
      for (let i = 0; i < streaks + embers; i++, next = (next + 1) % COUNT) {
        const ember = i >= streaks;
        const spread = (Math.random() - 0.5) * 0.36;
        bits.start.setXYZ(
          next,
          at.x + along.x * spread,
          at.y + along.y * spread,
          at.z + along.z * spread,
        );
        // Mostly on with the swing, some back along it, a fan to both sides, away from the face.
        const on = (ember ? 1.4 : 7) * Math.random() ** 0.6 * (i % 4 === 0 ? -0.6 : 1);
        const side = (Math.random() - 0.5) * (ember ? 2.2 : 4.5);
        const away = -Math.random() * (ember ? 1.2 : 2.5);
        bits.velocity.setXYZ(
          next,
          along.x * on + across.x * side + normal.x * away,
          along.y * on + across.y * side + normal.y * away + (ember ? Math.random() * 1.6 : 0),
          along.z * on + across.z * side + normal.z * away,
        );
        bits.born.setXYZ(next, bits.time.value, ember ? 1 : 0, Math.random());
        bits.tone.setXYZ(next, light.r, light.g, light.b);
      }
      bits.start.needsUpdate =
        bits.velocity.needsUpdate =
        bits.born.needsUpdate =
        bits.tone.needsUpdate =
          true;
      draw(0);
    },
    update(dt) {
      bits.time.value += dt;
      draw(dt);
    },
    clear() {
      for (const flash of flashes) flash.age = SLASH;
      bits.time.value += 2;
      draw(0);
    },
  };
}

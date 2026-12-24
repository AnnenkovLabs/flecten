import {
  BufferAttribute,
  BufferGeometry,
  type Color,
  DynamicDrawUsage,
  Points,
  ShaderMaterial,
  type Vector3,
} from "three";

const COUNT = 512;

export interface Fibres {
  object: Points;
  burst(at: Vector3, tone: Color, amount: number, speed?: number): void;
  update(dt: number): void;
}

/** Loose wool fibres: each point draws one short, turned strand that drifts and settles. */
export function createFibres(): Fibres {
  const geometry = new BufferGeometry();
  const attribute = (size: number): BufferAttribute =>
    new BufferAttribute(new Float32Array(COUNT * size), size).setUsage(DynamicDrawUsage);
  const start = attribute(3);
  const velocity = attribute(3);
  const born = attribute(1);
  const tone = attribute(3);
  born.array.fill(-10);
  geometry.setAttribute("position", start);
  geometry.setAttribute("velocity", velocity);
  geometry.setAttribute("born", born);
  geometry.setAttribute("tone", tone);
  const time = { value: 0 };
  const material = new ShaderMaterial({
    uniforms: { time },
    transparent: true,
    depthWrite: false,
    vertexShader: /* glsl */ `
      attribute vec3 velocity, tone;
      attribute float born;
      uniform float time;
      varying vec3 vTone;
      varying float fade;
      varying vec2 turn;
      varying float bend, size;
      void main() {
        float age = time - born;
        fade = age < 0.9 ? 1.0 - age / 0.9 : 0.0;
        vec3 p = position + velocity * (1.0 - exp(-age * 4.0)) / 4.0;
        p.y -= 0.22 * age * age;
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = fade > 0.0 ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
        gl_PointSize = 0.055 * projectionMatrix[1][1] * 460.0 / -view.z;
        float a = velocity.x * 23.0 + velocity.z * 17.0 + age * velocity.y * 3.0;
        turn = vec2(cos(a), sin(a));
        bend = fract(velocity.y * 41.0) * 2.4 - 1.2;
        size = 0.22 + fract(velocity.x * 29.0) * 0.24;
        vTone = tone;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone;
      varying float fade;
      varying vec2 turn;
      varying float bend, size;
      void main() {
        vec2 q = gl_PointCoord - 0.5;
        float along = dot(q, turn);
        float across = dot(q, vec2(-turn.y, turn.x)) - (along * along - size * size * 0.4) * bend;
        float a = smoothstep(0.07, 0.02, abs(across)) * smoothstep(size, size * 0.4, abs(along));
        if (a < 0.02) discard;
        gl_FragColor = vec4(vTone * 1.15, a * min(1.0, fade * 2.0));
        #include <colorspace_fragment>
      }`,
  });
  const object = new Points(geometry, material);
  object.frustumCulled = false;
  let next = 0;
  return {
    object,
    update: (dt) => (time.value += dt),
    burst(at, colour, amount, speed = 1) {
      for (let i = 0; i < amount; i++, next = (next + 1) % COUNT) {
        start.setXYZ(next, at.x, at.y, at.z);
        // Most stay close to the cut, a few stray far.
        const far = speed * (0.25 + Math.random() ** 2);
        velocity.setXYZ(
          next,
          (Math.random() - 0.5) * 2.6 * far,
          (Math.random() - 0.3) * 2.2 * far,
          (Math.random() - 0.7) * 1.5 * far,
        );
        born.setX(next, time.value - Math.random() * 0.06);
        tone.setXYZ(next, colour.r, colour.g, colour.b);
      }
      start.needsUpdate = velocity.needsUpdate = born.needsUpdate = tone.needsUpdate = true;
    },
  };
}

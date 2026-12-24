// A soft darkening of the whole view, so that the world is never changed in sight.
import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial } from "three";
import { FINISH } from "../room/glsl";

export interface Veil {
  object: Mesh;
  /** 0 clear to 1 dark. */
  readonly dark: number;
  /** Moves towards `goal` at the pace of a full change in `seconds`. */
  update(dt: number, goal: number, seconds: number): void;
  clear(): void;
}

export function createVeil(): Veil {
  const alpha = { value: 0 };
  const geometry = new BufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-1, -1, 0, 3, -1, 0, -1, 3, 0]), 3),
  );
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      uniforms: { alpha },
      transparent: true,
      depthTest: false,
      depthWrite: false,
      // Straight into clip space: the whole of each eye, wherever the head is.
      vertexShader: /* glsl */ `void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }`,
      fragmentShader: /* glsl */ `
        uniform float alpha;
        void main() {
          gl_FragColor = vec4(0.0035, 0.003, 0.009, alpha);
          ${FINISH}
        }`,
    }),
  );
  object.frustumCulled = false;
  object.renderOrder = 1000;
  object.visible = false;
  const clear = (): void => {
    alpha.value = 0;
    object.visible = false;
  };
  return {
    object,
    get dark() {
      return alpha.value;
    },
    update(dt, goal, seconds) {
      const step = dt / seconds;
      alpha.value += Math.max(-step, Math.min(step, goal - alpha.value));
      object.visible = alpha.value > 0;
    },
    clear,
  };
}

/** Over the eyes: the dark blink of a jump, and the soft edge that closes in while the floor moves. */
import { BufferAttribute, BufferGeometry, Mesh, ShaderMaterial } from "three";
import { FINISH } from "../room/glsl";

export function createShade(): {
  object: Mesh;
  /** `dark` covers the whole view, `edge` only its rim; both 0 to 1. */
  set(dark: number, edge: number): void;
} {
  const dark = { value: 0 };
  const edge = { value: 0 };
  const geometry = new BufferGeometry();
  geometry.setAttribute(
    "position",
    new BufferAttribute(new Float32Array([-1, -1, 0, 3, -1, 0, -1, 3, 0]), 3),
  );
  const object = new Mesh(
    geometry,
    new ShaderMaterial({
      uniforms: { dark, edge },
      transparent: true,
      depthTest: false,
      depthWrite: false,
      // The rim is measured in angle from straight ahead, the same in both lopsided eyes.
      vertexShader: /* glsl */ `
        varying vec2 slope;
        void main() {
          slope = (position.xy + vec2(projectionMatrix[2][0], projectionMatrix[2][1])) /
            vec2(projectionMatrix[0][0], projectionMatrix[1][1]);
          gl_Position = vec4(position.xy, 0.0, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform float dark, edge;
        varying vec2 slope;
        void main() {
          float rim = edge * 0.75 * smoothstep(0.72, 1.35, length(slope));
          gl_FragColor = vec4(0.0035, 0.003, 0.009, max(dark, rim));
          ${FINISH}
        }`,
    }),
  );
  object.frustumCulled = false;
  object.renderOrder = 999;
  object.visible = false;
  return {
    object,
    set(toDark, toEdge) {
      dark.value = toDark;
      edge.value = toEdge;
      object.visible = toDark > 0 || toEdge > 0;
    },
  };
}

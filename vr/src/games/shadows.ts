// What lies on the floor under whatever is in the air: a pool of its light on the ice, or a soft shadow.
import {
  Color,
  CustomBlending,
  DynamicDrawUsage,
  InstancedMesh,
  Object3D,
  OneFactor,
  OneMinusSrcAlphaFactor,
  PlaneGeometry,
  ShaderMaterial,
  type Vector3,
} from "three";
import { FINISH } from "../room/glsl";
import { vivid } from "./arena/shared";

export interface Shadows {
  object: InstancedMesh;
  start(): void;
  /** With a `tone` it is a pool of that light, drawn out along the ice; without one a shadow. */
  add(at: Vector3, radius: number, tone?: Color): void;
  end(): void;
}

export function createShadows(max: number): Shadows {
  // Premultiplied, so one material can both darken and add light.
  const material = new ShaderMaterial({
    transparent: true,
    depthWrite: false,
    blending: CustomBlending,
    blendSrc: OneFactor,
    blendDst: OneMinusSrcAlphaFactor,
    vertexShader: /* glsl */ `
      varying vec2 vAt;
      varying vec3 vTone;
      void main() {
        vAt = uv * 2.0 - 1.0;
        vTone = instanceColor;
        gl_Position = projectionMatrix * modelViewMatrix * instanceMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec2 vAt;
      varying vec3 vTone;
      void main() {
        float soft = max(0.0, 1.0 - length(vAt));
        float shadow = step(dot(vTone, vec3(1.0)), 0.001);
        gl_FragColor = vec4(vTone, 0.0);
        ${FINISH}
        gl_FragColor = vec4(gl_FragColor.rgb * soft * soft * (1.0 - shadow), soft * 0.5 * shadow);
      }`,
  });
  const object = new InstancedMesh(new PlaneGeometry(2, 2).rotateX(-Math.PI / 2), material, max);
  object.frustumCulled = false;
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  const light = new Color();
  object.setColorAt(0, light);
  object.instanceColor!.setUsage(DynamicDrawUsage);
  object.count = 0;
  const dummy = new Object3D();
  let count = 0;
  return {
    object,
    start: () => (count = 0),
    add(at, radius, tone) {
      if (count >= max) return;
      dummy.position.set(at.x, 0.02, at.z);
      const wide = radius * (1 + at.y * 0.35);
      dummy.scale.set(wide, 1, tone ? wide * 2.6 : wide);
      dummy.updateMatrix();
      object.setMatrixAt(count, dummy.matrix);
      object.setColorAt(count++, tone ? vivid(tone, light) : light.setScalar(0));
    },
    end() {
      object.count = count;
      object.instanceMatrix.needsUpdate = true;
      object.instanceColor!.needsUpdate = true;
    },
  };
}

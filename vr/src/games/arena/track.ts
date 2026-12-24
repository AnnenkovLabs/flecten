// The ice road to the horizon: near black, with the light lines in it and the lamps lying on it.
import { Mesh, PlaneGeometry, ShaderMaterial } from "three";
import { FINISH } from "../../room/glsl";
import { noiseTexture } from "../../room/noise";
import { ARCHES, TRACK } from "./layout";
import { DECK_GLSL, GLOW_GLSL, GLSL, type Shared } from "./shared";

export function createTrack(shared: Shared): Mesh {
  const material = new ShaderMaterial({
    uniforms: { ...shared, noise: { value: noiseTexture() } },
    vertexShader: /* glsl */ `
      varying vec3 vWorld;
      varying vec2 vAt;
      void main() {
        vAt = position.xz;
        vec4 world = modelMatrix * vec4(position, 1.0);
        vWorld = world.xyz;
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D noise;
      uniform float light, sky;
      uniform float arch[${ARCHES.count}];
      uniform vec3 high;
      uniform vec3 wash[2];
      varying vec3 vWorld;
      varying vec2 vAt;
      ${GLSL}
      ${DECK_GLSL}
      ${GLOW_GLSL}

      void main() {
        vec3 away = cameraPosition - vWorld;
        float dist = length(away);
        float graze = 1.0 - clamp(away.y / dist, 0.0, 1.0);
        float fres = graze * graze * graze * graze;
        float x = vAt.x;
        float z = vAt.y;

        vec3 c = vec3(0.0006, 0.0018, 0.0062);
        float cloud = texture2D(noise, vec2(x * 0.21 + 0.4, z * 0.045)).r;
        c += vec3(0.0005, 0.0022, 0.006) * smoothstep(0.35, 0.7, cloud);
        c += (HAZE + high * sky * 0.035) * fres;
        float column = texture2D(noise, vec2(x * 0.62 + 0.15 + cloud * 0.12, z * 0.006)).g;
        c += high * sky * smoothstep(0.5, 0.8, column) * (0.006 + fres * 0.09);
        // Fine scratches, only near enough to be seen as such.
        float near = 1.0 - smoothstep(3.0, 11.0, dist);
        if (near > 0.0) {
          // Stretched a hundredfold, the noise turns into straight skate strokes at two slants.
          float a = texture2D(noise, vec2((x * 0.94 + z * 0.34) * 1.7, (z * 0.94 - x * 0.34) * 0.016)).r;
          float cut = line(abs(a - 0.52), 0.0016, max(fwidth(a), 0.001));
          c += (vec3(0.004, 0.009, 0.02) + wash[x > 0.0 ? 1 : 0] * 0.3) * cut * near;
        }

        c += wash[x > 0.0 ? 1 : 0] * (0.03 + 0.18 * smoothstep(0.4, 1.3, abs(x)) + fres * 0.3);
        // Each arch lies on the ice under it, drawn out towards the eye.
        float k = (${ARCHES.first.toFixed(1)} - z) / ${ARCHES.every.toFixed(2)};
        int i = int(clamp(floor(k + 0.5), 0.0, ${(ARCHES.count - 1).toFixed(1)}));
        float off = (k - float(i)) * ${ARCHES.every.toFixed(2)};
        float across = 0.35 + 0.65 * smoothstep(0.2, 1.25, abs(x));
        c += tone * arch[i] * exp(-off * off * 1.6) * 0.09 * across * (0.6 + 0.8 * cloud);

        c += lanes(vAt);
        c += struck(vWorld.xz);
        c = misted(c, dist * 0.5);
        gl_FragColor = vec4(c * light, 1.0);
        ${FINISH}
      }`,
  });
  const length = TRACK.near - TRACK.far;
  const geometry = new PlaneGeometry(TRACK.half * 2, length)
    .rotateX(-Math.PI / 2)
    .translate(0, -0.012, TRACK.near - length / 2);
  const mesh = new Mesh(geometry, material);
  mesh.frustumCulled = false;
  return mesh;
}

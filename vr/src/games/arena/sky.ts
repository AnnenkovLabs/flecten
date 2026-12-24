// A clear moonless sky: stars, and a northern light that is nearly gone when quiet and fills it in the drop.
import { Mesh, ShaderMaterial, SphereGeometry } from "three";
import { FINISH } from "../../room/glsl";
import { noiseTexture } from "../../room/noise";
import { GLSL, type Shared } from "./shared";

export function createSky(shared: Shared): Mesh {
  const material = new ShaderMaterial({
    uniforms: { ...shared, noise: { value: noiseTexture() } },
    side: 1,
    depthWrite: false,
    vertexShader: /* glsl */ `
      varying vec3 ray;
      void main() {
        ray = position;
        // Infinitely far: only the turn of the head moves it.
        vec4 at = projectionMatrix * vec4(mat3(viewMatrix) * position, 1.0);
        gl_Position = at.xyww;
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D noise;
      uniform float time, sky, light;
      uniform vec3 high;
      varying vec3 ray;
      ${GLSL}
      float hash(vec2 p) { return fract(sin(dot(p, vec2(41.7, 289.3))) * 43758.5453); }

      // One curtain: a bright hem, fine rays fading upwards. h is the height above the hem in radians.
      float curtain(float h, float tall, float ray) {
        if (h < -0.04) return 0.0;
        float body = smoothstep(-0.02, 0.03, h) * exp(-max(h, 0.0) / tall);
        float rays = mix(0.7, 0.1 + 2.0 * smoothstep(0.38, 0.72, ray), clamp(h * 9.0 + 0.3, 0.0, 1.0));
        float edge = (h - 0.012) / 0.016;
        return body * rays + 0.45 * exp(-edge * edge) * (0.3 + ray);
      }

      void main() {
        vec3 d = normalize(ray);
        // Radians to the right of straight ahead, and above the level.
        float az = atan(d.x, -d.z);
        float el = asin(clamp(d.y, -1.0, 1.0));
        vec3 c = mix(HAZE, vec3(0.0011, 0.0022, 0.0085), smoothstep(0.0, 0.34, el));
        c = mix(c, vec3(0.0004, 0.0008, 0.004), smoothstep(0.34, 1.35, el));

        vec2 grid = vec2(az * cos(el), el) * 62.0;
        vec2 cell = floor(grid);
        vec2 f = fract(grid) - 0.5 - (vec2(hash(cell + 3.0), hash(cell + 9.0)) - 0.5) * 0.6;
        float lot = hash(cell);
        float star = step(0.93, lot) * smoothstep(0.08 + 0.05 * step(0.99, lot), 0.0, length(f)) * smoothstep(0.03, 0.2, el);
        c += vec3(0.2, 0.25, 0.42) * star * (0.6 + 0.4 * sin(time * (0.7 + hash(cell + 1.0) * 1.4) + lot * 60.0));

        // Quiet parts keep to the front; a full sky reaches all round and overhead.
        float wide = mix(1.0 - smoothstep(1.2, 2.4, abs(az)), 1.0, clamp(sky, 0.0, 1.0));
        if (sky > 0.005 && el > 0.08) {
          vec2 fold = texture2D(noise, vec2(az * 0.2 + time * 0.005, 0.13 + time * 0.007)).rg;
          float swing = az * 3.3 + time * 0.21 + fold.g * 7.0;
          float u = az + sin(swing) * 0.085;
          vec2 rays = texture2D(noise, vec2(u * 2.6 + time * 0.003, el * 0.07 - time * 0.008)).rg;
          float bunch = 0.6 + 0.9 * pow(0.5 + 0.5 * cos(swing), 4.0);
          float tall = 0.08 + 0.22 * sky;
          float base = 0.27 + (fold.r - 0.5) * 0.42 + 0.035 * sin(u * 6.0 - time * 0.33);
          float low = curtain(el - base, tall, rays.r) * bunch;
          float base2 = 0.56 + (fold.g - 0.5) * 0.5 + 0.06 * sin(u * 3.0 + time * 0.19);
          float mid = curtain(el - base2, tall * 1.4, rays.g) * (1.6 - bunch);
          float top = curtain(el - 0.95 - (fold.r - 0.5) * 0.5, 0.35, rays.r) * smoothstep(0.45, 1.0, sky);
          vec3 glow = high * low * 0.75 + mix(high, IRIS, 0.75) * mid * 0.55 + mix(high, IRIS, 0.5) * top * 0.4;
          // The horizon stays dark, so what flies in from there reads.
          float clear = smoothstep(0.08, 0.26, el);
          c += (glow + high * 0.03 * exp(-abs(el - 0.5) * 3.0)) * wide * clear * sky * 0.62;
        }
        gl_FragColor = vec4(c * light, 1.0);
        ${FINISH}
      }`,
  });
  const mesh = new Mesh(new SphereGeometry(10, 32, 16), material);
  mesh.frustumCulled = false;
  // After the solid things, so hidden sky costs nothing.
  mesh.renderOrder = 5;
  return mesh;
}

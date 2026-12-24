import { Mesh, ShaderMaterial, SphereGeometry } from "three";
import { NOISE, OUTPUT } from "./glsl";
import { EYE, RADIANS } from "./projection";

/** The farthest shell: indigo above, a last mauve low down, stars, a soft moon behind thin cloud. */
export function sky(time: { value: number }): Mesh {
  const material = new ShaderMaterial({
    uniforms: { time },
    side: 2,
    vertexShader: /* glsl */ `
      varying vec3 ray;
      void main() {
        ray = position;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform float time;
      varying vec3 ray;
      ${NOISE}
      float fbm(vec2 p) {
        return noise(p) * 0.5 + noise(p * 2.03) * 0.25 + noise(p * 4.1) * 0.15 + noise(p * 8.3) * 0.1;
      }
      void main() {
        vec3 d = normalize(ray);
        // Degrees: to the right of straight ahead, and above the level.
        vec2 at = vec2(atan(d.x, -d.z), asin(d.y)) / ${RADIANS.toFixed(8)};
        float h = at.y;
        vec3 c = mix(vec3(0.25, 0.11, 0.2), vec3(0.1, 0.068, 0.22), smoothstep(3.0, 9.0, h));
        c = mix(c, vec3(0.022, 0.032, 0.14), smoothstep(7.0, 15.0, h));
        c = mix(c, vec3(0.005, 0.008, 0.05), smoothstep(14.0, 40.0, h));
        vec2 grid = at * 1.5;
        vec2 cell = floor(grid);
        vec2 f = fract(grid) - 0.5 - (vec2(hash(cell + 3.0), hash(cell + 9.0)) - 0.5) * 0.6;
        float lot = hash(cell);
        float star = step(0.88, lot) * smoothstep(0.075 + 0.05 * step(0.985, lot), 0.0, length(f)) * smoothstep(7.0, 13.0, h);
        c += vec3(0.6, 0.66, 0.95) * star * (0.65 + 0.35 * sin(time * (0.6 + hash(cell + 1.0)) + lot * 40.0));
        // The moon, its craters and the wide glow round it.
        vec2 m = at - vec2(19.0, 13.0);
        float r = length(m);
        float disc = smoothstep(1.5, 1.4, r);
        vec3 face = vec3(0.98, 0.9, 0.76) * (1.0 - 0.22 * smoothstep(0.42, 0.75, fbm(m * 1.9 + 3.0))) * (1.0 - 0.16 * smoothstep(0.4, 1.5, r));
        c = mix(c, face, disc);
        c += vec3(0.4, 0.4, 0.66) * (exp(-r * 0.75) * 0.22 + exp(-r * 2.2) * 0.4) * (1.0 - disc);
        vec2 p = vec2(at.x * 0.09 + time * 0.006, at.y * 0.42);
        float cloud = smoothstep(0.46, 0.82, fbm(p + fbm(p * 2.0) * 0.6)) * smoothstep(5.0, 9.0, h) * (1.0 - smoothstep(20.0, 28.0, h));
        vec3 lit = vec3(0.07, 0.055, 0.17) + vec3(0.34, 0.29, 0.44) * exp(-r * 0.34);
        c = mix(c, lit, cloud * 0.68);
        gl_FragColor = vec4(c, 1.0);
        ${OUTPUT}
      }`,
  });
  // A patch of a sphere: 110 degrees to each side, from a little below level to high overhead.
  const geometry = new SphereGeometry(
    27,
    24,
    12,
    1.5 * Math.PI - 110 * RADIANS,
    220 * RADIANS,
    20 * RADIANS,
    78 * RADIANS,
  );
  const mesh = new Mesh(geometry, material);
  mesh.position.set(...EYE);
  mesh.frustumCulled = false;
  return mesh;
}

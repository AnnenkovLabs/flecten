/** Charred logs with glowing cracks over a bed of pulsing coals. Its own light, so it is not baked. */
import {
  BufferAttribute,
  type BufferGeometry,
  CircleGeometry,
  CylinderGeometry,
  IcosahedronGeometry,
  Mesh,
  ShaderMaterial,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { seeded } from "./geometry";
import { FINISH } from "./glsl";
import { FAR_YAW, FIREPLACE, onHearth } from "./layout";
import { noiseTexture } from "./noise";

/** `kind`: 0 bark, 1 the cut end of a log, 2 a coal. */
function tagged(geometry: BufferGeometry, kind: number): BufferGeometry {
  const plain = geometry.index ? geometry.toNonIndexed() : geometry;
  plain.setAttribute(
    "kind",
    new BufferAttribute(new Float32Array(plain.getAttribute("position").count).fill(kind), 1),
  );
  return plain;
}

/** One split log: knobbly bark and two pale charred ends. `along` turns it on the grate. */
function log(
  dx: number,
  y: number,
  out: number,
  radius: number,
  length: number,
  along: number,
  tip: number,
  seed: number,
): BufferGeometry[] {
  const random = seeded(seed);
  const bark = new CylinderGeometry(radius, radius * 0.9, length, 14, 7, true).rotateZ(Math.PI / 2);
  const p = bark.getAttribute("position");
  const lumps = Array.from({ length: 5 }, () => random() * 6);
  for (let i = 0; i < p.count; i++) {
    const a = Math.atan2(p.getZ(i), p.getY(i));
    const k =
      1 +
      0.11 * Math.sin(a * 3 + p.getX(i) * 31 + lumps[0]!) +
      0.07 * Math.sin(a * 7 - p.getX(i) * 57 + lumps[1]!);
    p.setXYZ(i, p.getX(i), p.getY(i) * k, p.getZ(i) * k);
  }
  bark.computeVertexNormals();
  const ends = [-1, 1].map((side) =>
    tagged(
      new CircleGeometry(radius * 0.94, 14)
        .rotateY((side * Math.PI) / 2)
        .translate((side * length) / 2, 0, 0),
      1,
    ),
  );
  const at = new Vector3(...onHearth(dx, y, out));
  return [tagged(bark, 0), ...ends].map((g) =>
    g
      .rotateZ(tip)
      .rotateY(FAR_YAW + along)
      .translate(at.x, at.y, at.z),
  );
}

export function createEmbers(time: { value: number }, strength: { value: number }): Mesh {
  const y = FIREPLACE.floor;
  const parts = [
    ...log(-0.02, y + 0.1, 0.14, 0.055, 0.52, 0.12, 0.03, 3),
    ...log(0.05, y + 0.095, 0.245, 0.045, 0.42, -0.2, -0.06, 9),
    ...log(-0.06, y + 0.175, 0.185, 0.04, 0.38, 0.55, 0.16, 21),
  ];
  const random = seeded(44);
  for (let i = 0; i < 70; i++) {
    const r = Math.sqrt(random());
    const a = random() * Math.PI * 2;
    const size = 0.016 + random() * 0.022;
    const at = onHearth(
      Math.cos(a) * r * 0.34,
      y + 0.01 + (1 - r) * 0.025 * random(),
      0.18 + Math.sin(a) * r * 0.11,
    );
    parts.push(
      tagged(
        new IcosahedronGeometry(size, 0)
          .scale(1.2, 0.62, 1)
          .rotateY(random() * 6)
          .translate(...at),
        2,
      ),
    );
  }
  for (const part of parts) part.deleteAttribute("uv");
  const material = new ShaderMaterial({
    uniforms: { time, strength, noise: { value: noiseTexture() } },
    vertexShader: /* glsl */ `
      attribute float kind;
      varying float what;
      varying vec3 world, facing;
      void main() {
        what = kind;
        world = position;
        facing = normal;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform float time, strength;
      uniform sampler2D noise;
      varying float what;
      varying vec3 world, facing;
      void main() {
        vec2 q = vec2(world.x * 7.5 + world.z * 2.0, world.y * 17.0 + world.z * 9.0);
        float grain = texture2D(noise, q).r;
        float crack = 1.0 - smoothstep(0.0, 0.032, abs(texture2D(noise, q * 0.72 + 0.31).g - 0.5));
        // Heat wanders over the coals.
        float breath = texture2D(noise, q * 0.12 + vec2(time * 0.07, -time * 0.045)).g;
        float pulse = smoothstep(0.28, 0.72, breath) * (0.82 + 0.18 * sin(time * 3.1 + world.x * 40.0));
        vec3 c = vec3(0.028, 0.017, 0.015) * (0.6 + grain);
        float glow;
        if (what > 1.5) glow = (0.18 + pulse * 1.1) * smoothstep(0.3, 0.7, grain + crack * 0.4);
        else if (what > 0.5) {
          glow = smoothstep(0.42, 0.62, grain) * 0.22 * pulse;
          c = vec3(0.14, 0.07, 0.035) * (0.5 + grain);
        } else {
          float under = smoothstep(0.7, -0.7, facing.y);
          glow = crack * (0.25 + pulse) * (0.35 + under) + under * pulse * 0.25;
          // Flame light catches the upper bark.
          c += vec3(0.11, 0.035, 0.006) * max(0.0, facing.y) * grain * strength;
        }
        c += mix(vec3(0.9, 0.09, 0.004), vec3(2.2, 0.75, 0.08), smoothstep(0.55, 1.2, glow)) * glow * strength;
        gl_FragColor = vec4(c, 1.0);
        ${FINISH}
      }`,
  });
  return new Mesh(mergeGeometries(parts)!, material);
}

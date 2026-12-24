/** The painted depth layers: each stands on its own shell round the seat, and its lamps are switched here. */
import {
  BufferGeometry,
  Float32BufferAttribute,
  LinearFilter,
  LinearMipmapLinearFilter,
  Mesh,
  NoColorSpace,
  ShaderMaterial,
  SRGBColorSpace,
  Texture,
  type Vector2,
  type Vector4,
} from "three";
import { COVERAGE } from "../glsl";
import { NOISE, OUTPUT } from "./glsl";
import { angleAt, CELL, direction, EYE, type Layer, type Manifest } from "./projection";

export interface LayerUniforms {
  time: { value: number };
  /** 1 while good news keeps every window lit. */
  late: { value: number };
  /** Minute and hour hand, radians clockwise from twelve. */
  hands: { value: Vector2 };
  /** Colour of the firework light on the snow, and how strong. */
  flare: { value: Vector4 };
}

export async function picture(url: string, colour = true): Promise<Texture> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}, run \`bun vr/scripts/town.ts\``);
  const texture = new Texture(
    await createImageBitmap(await response.blob(), {
      colorSpaceConversion: "none",
      premultiplyAlpha: "none",
    }),
  );
  texture.flipY = false;
  texture.colorSpace = colour ? SRGBColorSpace : NoColorSpace;
  texture.magFilter = LinearFilter;
  texture.minFilter = colour ? LinearMipmapLinearFilter : LinearFilter;
  texture.generateMipmaps = colour;
  texture.anisotropy = 4;
  texture.needsUpdate = true;
  return texture;
}

/**
 * The painting covers what the chair sees through the window. Someone standing by it looks further
 * aside, so this many degrees of each end are laid out again, mirrored.
 */
const MIRROR = 30;

function geometryOf(layer: Layer, mask: Manifest["mask"]): BufferGeometry {
  const position: number[] = [];
  const uv: number[] = [];
  const lamp: number[] = [];
  const muv: number[] = [];
  const index: number[] = [];
  const vertex = (
    px: number,
    py: number,
    radius: number,
    kind: number,
    seed: number,
    lx: number,
    ly: number,
    mx: number,
    my: number,
    end: number | undefined,
  ): void => {
    const painted = angleAt(layer.az, px);
    const azimuth = end === undefined ? painted : 2 * end - painted;
    const [x, y, z] = direction(azimuth, angleAt(layer.el, py));
    position.push(EYE[0] + x * radius, EYE[1] + y * radius, EYE[2] + z * radius);
    uv.push(px / layer.width, py / layer.height);
    lamp.push(kind, seed, lx, ly);
    muv.push(mx / mask.width, my / mask.height);
  };
  const quad = (): void => {
    const a = position.length / 3 - 4;
    index.push(a, a + 2, a + 1, a + 1, a + 2, a + 3);
  };

  // Grid lines every cell, and wherever the pixel density changes.
  const lines = (size: number, table: Layer["az"]): number[] =>
    [
      ...new Set([
        ...Array.from({ length: Math.ceil(size / CELL) }, (_, i) => i * CELL),
        ...table.map(([, p]) => p).filter((p) => p > 0 && p < size),
        size,
      ]),
    ].sort((a, b) => a - b);
  const xs = lines(layer.width, layer.az);
  const ys = lines(layer.height, layer.el);
  const columns = Math.ceil(layer.width / CELL);
  const used = new Set(layer.cells);
  const ends = [layer.az[0]![0], layer.az[layer.az.length - 1]![0]];
  /** Where a piece between these pixel columns is drawn: in its place, and mirrored when near an end. */
  const copies = (from: number, to: number): Array<number | undefined> => [
    undefined,
    ...ends.filter((end) =>
      [from, to].every((px) => Math.abs(angleAt(layer.az, px) - end) <= MIRROR),
    ),
  ];
  for (let j = 0; j < ys.length - 1; j++) {
    for (let i = 0; i < xs.length - 1; i++) {
      if (!used.has(Math.floor(xs[i]! / CELL) + Math.floor(ys[j]! / CELL) * columns)) continue;
      for (const end of copies(xs[i]!, xs[i + 1]!)) {
        for (const [x, y] of [
          [xs[i]!, ys[j]!],
          [xs[i + 1]!, ys[j]!],
          [xs[i]!, ys[j + 1]!],
          [xs[i + 1]!, ys[j + 1]!],
        ] as const) {
          vertex(x, y, layer.radius, 0, 0, 0, 0, 0, 0, end);
        }
        quad();
      }
    }
  }
  // Lit things again, a hair nearer, with their own mask.
  for (const light of layer.lights) {
    for (const end of copies(light.x, light.x + light.w)) {
      for (const [i, j] of [
        [0, 0],
        [1, 0],
        [0, 1],
        [1, 1],
      ] as const) {
        vertex(
          light.x + i * light.w,
          light.y + j * light.h,
          layer.radius - 0.03,
          light.kind,
          light.seed,
          i,
          1 - j,
          light.mx + i * light.w,
          light.my + j * light.h,
          end,
        );
      }
      quad();
    }
  }

  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
  geometry.setAttribute("uv", new Float32BufferAttribute(uv, 2));
  geometry.setAttribute("lamp", new Float32BufferAttribute(lamp, 4));
  geometry.setAttribute("muv", new Float32BufferAttribute(muv, 2));
  geometry.setIndex(index);
  return geometry;
}

export function layerMesh(
  layer: Layer,
  mask: Manifest["mask"],
  map: Texture,
  lights: Texture,
  uniforms: LayerUniforms,
): Mesh {
  const material = new ShaderMaterial({
    uniforms: { map: { value: map }, lights: { value: lights }, ...uniforms },
    ...COVERAGE,
    side: 2,
    vertexShader: /* glsl */ `
      attribute vec4 lamp;
      attribute vec2 muv;
      varying vec2 at, mat;
      varying vec4 is;
      void main() {
        at = uv;
        mat = muv;
        is = lamp;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D map, lights;
      uniform float time, late;
      uniform vec2 hands;
      uniform vec4 flare;
      varying vec2 at, mat;
      varying vec4 is;
      ${NOISE}

      // Distance from p to the hand that points at this angle.
      float hand(vec2 p, float angle, float reach) {
        vec2 to = vec2(sin(angle), cos(angle)) * reach;
        return length(p - to * clamp(dot(p, to) / dot(to, to), -0.15, 1.0));
      }

      void main() {
        vec4 texel = texture2D(map, at);
        // A crisp edge a pixel wide, which multisampling turns smooth.
        float cover = (texel.a - 0.5) / max(fwidth(texel.a), 0.001) + 0.5;
        if (cover <= 0.01) discard;
        vec3 c = texel.rgb;
        if (is.x > 0.5) {
          float kind = floor(is.x + 0.5), seed = is.y;
          vec2 local = is.zw;
          vec2 glass = texture2D(lights, mat).rg;
          float on = glass.r;
          if (kind < 1.5) {
            // Some sleep until there is good news; some put the light out now and then.
            float out_ = seed > 0.8 ? 1.0 - late : seed > 0.55 ? smoothstep(0.9, 0.96, sin(time * (0.03 + seed * 0.05) + seed * 90.0)) * (1.0 - late) : 0.0;
            vec3 lit = c * (0.96 + 0.07 * noise(vec2(time * 2.3 + seed * 50.0, seed * 9.0)) + 0.12 * late);
            // Somebody walks past inside.
            float pass = fract(time / (34.0 + seed * 50.0) + seed * 7.0) / 0.12;
            if (pass < 1.0) {
              vec2 q = local - vec2(mix(-0.35, 1.35, pass), 0.0);
              float head = 1.0 - smoothstep(0.13, 0.17, length((q - vec2(0.0, 0.5 + 0.015 * sin(pass * 40.0))) * vec2(1.0, 1.15)));
              float body = 1.0 - smoothstep(0.26, 0.31, length((q - vec2(0.0, 0.08)) * vec2(1.0, 0.95)));
              lit = mix(lit, lit * vec3(0.2, 0.1, 0.1), max(head, body));
            }
            c = mix(c, mix(lit, vec3(0.012, 0.018, 0.05), out_), on);
          } else if (kind < 2.5) {
            c = mix(c, c * (0.86 + 0.2 * noise(vec2(time * 3.1 + seed * 70.0, seed))), on);
          } else if (kind < 3.5) {
            // Each bulb breathes in its turn.
            c = mix(c, c * (0.75 + 0.55 * max(0.0, sin(time * 1.4 + glass.g * 6.283))), on);
          } else {
            vec2 p = local - 0.5;
            float soft = fwidth(p.x) * 0.8;
            float ink = min(hand(p, hands.x, 0.33) - 0.018, hand(p, hands.y, 0.22) - 0.028);
            c = mix(c, vec3(0.012, 0.006, 0.004), (1.0 - smoothstep(-soft, soft, min(ink, length(p) - 0.045))) * step(length(p), 0.42));
          }
        }
        // Fireworks wash their colour over whatever is pale, which is the snow on the ground and the roofs:
        // they take some of the night's blue away as well as adding their own light, or gold would only whiten.
        float pale = dot(c, vec3(0.3, 0.45, 0.45));
        c = c * (1.0 - (1.0 - flare.rgb) * flare.a * 0.35) + flare.rgb * flare.a * pale;
        gl_FragColor = vec4(c, clamp(cover, 0.0, 1.0));
        ${OUTPUT}
      }`,
  });
  const mesh = new Mesh(geometryOf(layer, mask), material);
  mesh.frustumCulled = false;
  return mesh;
}

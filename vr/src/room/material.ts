/** The room's own shader: baked light in two moving layers, relief in the grain, and no scene lights. */
import { DoubleSide, FrontSide, ShaderMaterial, Texture } from "three";
import type { Surface } from "./builder";
import { FINISH, RANGE } from "./glsl";
import { OILED, oiledUniforms } from "./oiled";
import { RUG_PATTERN, rugUniforms } from "./rug";
import { grains } from "./textures";

export interface RoomLight {
  /** Lamp, window and bulbs. */
  lamp: { value: number };
  fire: { value: number };
  /** 0 at the table, 1 in a round, when the floor forgets the table's shade. */
  away: { value: number };
  mapA: { value: Texture };
  mapB: { value: Texture };
  /** Per texel, the direction most of the light comes from. */
  mapDir: { value: Texture };
}

/** Warm light that has been round the room a few times: the darkest corner stays a colour, not a hole. */
const BOUNCE = /* glsl */ `vec3(0.11, 0.082, 0.066)`;

const vertex = /* glsl */ `
  attribute vec3 color;
  attribute float layer;
  varying vec3 vColor;
  varying vec2 vUv;
  varying float vLayer;
  #ifdef LIT
    attribute vec2 lmUv, lmAway;
    varying vec2 vLm, vLmAway;
    varying vec3 vWorld, vNormal;
  #else
    attribute vec3 lightA, lightB;
    uniform float lamp, fire;
    varying vec3 vLight;
  #endif
  void main() {
    vColor = color;
    vUv = uv;
    vLayer = layer;
    #ifdef LIT
      vLm = lmUv;
      vLmAway = lmAway;
      vWorld = (modelMatrix * vec4(position, 1.0)).xyz;
      // The room is never turned or scaled.
      vNormal = normal;
    #else
      vLight = (lightA * lightA * lamp + lightB * lightB * fire) * RANGE;
      vLight = sqrt(vLight * vLight + ${BOUNCE} * ${BOUNCE} * lamp * lamp);
    #endif
    gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  }`;

const fragment = /* glsl */ `
  uniform mediump sampler2DArray grain;
  uniform float means[5];
  varying vec3 vColor;
  varying vec2 vUv;
  varying float vLayer;
  #ifdef LIT
    uniform sampler2D mapA, mapB, mapDir;
    uniform float lamp, fire, away;
    varying vec2 vLm, vLmAway;
    varying vec3 vWorld, vNormal;

    /** The normal the grain would have if it were carved, a couple of millimetres deep. */
    vec3 carved(vec3 n, float height) {
      vec3 dx = dFdx(vWorld), dy = dFdy(vWorld);
      vec3 across = cross(dy, n), along = cross(n, dx);
      float det = dot(dx, across);
      vec3 slope = sign(det) * (dFdx(height) * across + dFdy(height) * along);
      return normalize(abs(det) * n - slope);
    }
  #else
    varying vec3 vLight;
  #endif
  #ifdef OILED
    ${OILED}
  #endif
  #ifdef RUG
    ${RUG_PATTERN}
  #endif
  void main() {
    int layer = int(vLayer + 0.5);
    float g = texture(grain, vec3(vUv, float(layer))).r / means[layer];
    vec3 tone = vColor * g;
    #ifdef LIT
      vec3 a = texture2D(mapA, vLm).rgb;
      vec3 b = texture2D(mapB, vLm).rgb;
      if (away > 0.0) {
        a = mix(a, texture2D(mapA, vLmAway).rgb, away);
        b = mix(b, texture2D(mapB, vLmAway).rgb, away);
      }
      vec3 light = (a * a * lamp + b * b * fire) * RANGE;
      vec3 n = normalize(vNormal);
      float height = g * 0.0016;
      #ifdef RUG
        float braid;
        tone = rugTone(braid) * g;
        height += braid * 0.006;
      #endif
      vec3 lean = texture2D(mapDir, vLm).rgb * 2.0 - 1.0;
      light *= clamp(1.0 + dot(carved(n, height) - n, lean) * 1.5, 0.5, 1.6);
      light = sqrt(light * light + ${BOUNCE} * ${BOUNCE} * lamp * lamp);
    #else
      vec3 light = vLight;
    #endif
    vec3 col = tone * light;
    #ifdef OILED
      col += sheen(n, g);
    #endif
    gl_FragColor = vec4(col, 1.0);
    ${FINISH}
  }`;

export function createRoomMaterials(): {
  light: RoomLight;
  lit: Record<Surface, ShaderMaterial>;
  vertex: ShaderMaterial;
} {
  const { map, means } = grains();
  const light: RoomLight = {
    lamp: { value: 1 },
    fire: { value: 1 },
    away: { value: 0 },
    mapA: { value: new Texture() },
    mapB: { value: new Texture() },
    mapDir: { value: new Texture() },
  };
  const material = (
    defines: Record<string, string>,
    lit: boolean,
    own: object = {},
  ): ShaderMaterial =>
    new ShaderMaterial({
      uniforms: { grain: { value: map }, means: { value: means }, ...light, ...own },
      defines: { RANGE: RANGE.toFixed(1), ...defines },
      vertexShader: vertex,
      fragmentShader: fragment,
      // Leaves, pictures and folds are single sheets that must read from both sides.
      side: lit ? FrontSide : DoubleSide,
    });
  return {
    light,
    lit: {
      plain: material({ LIT: "" }, true),
      oiled: material({ LIT: "", OILED: "" }, true, oiledUniforms()),
      rug: material({ LIT: "", RUG: "" }, true, rugUniforms()),
    },
    vertex: material({}, false),
  };
}

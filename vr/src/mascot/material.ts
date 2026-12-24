import {
  Color,
  type IUniform,
  MeshDepthMaterial,
  ShaderMaterial,
  type Vector2,
  type Vector3,
  type Vector4,
} from "three";
import { COVERAGE } from "../room/glsl";
import type { Character } from "./characters";
import { FACE } from "./face";
import { SKIN, type Skeleton } from "./rig";

export interface PlushLight {
  /** Lamp dimming during a round, and the fire's flicker. */
  warm: IUniform<number>;
  fire: IUniform<number>;
  /** World position of the glowing laptop screen. */
  screen: IUniform<Vector3>;
  lampAt: IUniform<Vector3>;
  fireAt: IUniform<Vector3>;
}
export interface FaceUniforms {
  face: IUniform<Vector3>;
  look: IUniform<Vector2>;
  lids: IUniform<Vector2>;
  brows: IUniform<Vector2>;
  mouth: IUniform<Vector4>;
  blush: IUniform<number>;
}

const vertex = /* glsl */ `
  attribute float occlusion;
  uniform float hair, shells;
  varying vec3 vBody;
  varying vec3 vRest;
  varying vec3 vNormal;
  varying vec3 vWorld;
  varying float vOcclusion;
  varying float vShell;
  varying float vRipple;
  varying vec2 vBehind;
  #ifdef CAT
    attribute vec4 pose;   // breathing, ear (signed by side), head, paw
    uniform vec4 cat;      // breath, right ear, left ear, stretch
    varying vec4 vPose;
  #endif
  ${SKIN}
  void main() {
    vShell = 0.0;
    vec3 p = position;
    vec3 n = normal;
    #ifdef FUR
      vShell = float(gl_InstanceID + 1) / shells;
      // The tail is a pompom, a little fuller than the rest.
      p += normal * hair * vShell * (1.0 + seat.w * 0.7);
    #endif
    vBehind = seat.yw;
    #ifdef CAT
      vPose = pose;
      p += normal * pose.x * cat.x;
      float ear = pose.y > 0.0 ? cat.y * pose.y : cat.z * -pose.y;
      p.x += ear * sign(pose.y) * 0.13;
      p.y -= ear * 0.05;
      p += vec3(0.0, 0.17, 0.08) * pose.z * cat.w + vec3(0.0, 0.02, 0.24) * pose.w * cat.w;
    #endif
    vRest = normal;
    vBody = position;
    skin(p, n);
    vRipple = ripple_;
    // Hairs lean down a little under their own weight.
    p.y -= hair * 0.4 * vShell * vShell;
    vOcclusion = occlusion;
    vec3 s = vec3(dot(modelMatrix[0].xyz, modelMatrix[0].xyz), dot(modelMatrix[1].xyz, modelMatrix[1].xyz), dot(modelMatrix[2].xyz, modelMatrix[2].xyz));
    vNormal = normalize(mat3(modelMatrix) * (n / s));
    vec4 world = modelMatrix * vec4(p, 1.0);
    vWorld = world.xyz;
    gl_Position = projectionMatrix * viewMatrix * world;
  }`;

const fragment = /* glsl */ `
  uniform vec3 tone, shade, shine, screen, lampAt, fireAt;
  uniform float warm, fire;
  varying float vRipple;
  varying vec2 vBehind;
  uniform vec4 seatAt;
  varying vec3 vBody;
  varying vec3 vRest;
  varying vec3 vNormal;
  varying vec3 vWorld;
  varying float vOcclusion;
  varying float vShell;
  #ifdef CAT
    uniform float dim;
    varying vec4 vPose;
  #endif
  ${FACE}

  float hash(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
  }
  float vnoise(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
      mix(mix(hash(i), hash(i + vec3(1, 0, 0)), f.x), mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), f.x), f.y),
      mix(mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), f.x), mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), f.x), f.y),
      f.z);
  }
  /** Stocking stitch: V shaped loops in columns. */
  float knit(vec2 p) {
    vec2 c = p / vec2(0.088, 0.068);
    float fade = 1.0 - smoothstep(0.35, 0.9, max(fwidth(c.x), fwidth(c.y)));
    vec2 f = fract(c);
    float x = abs(f.x - 0.5);
    float loop = sin(fract(f.y - x * 1.3) * 3.14159);
    float column = sin(clamp(x * 2.0, 0.0, 1.0) * 3.14159);
    return (loop * (0.45 + 0.55 * column) - 0.45) * fade;
  }

  void main() {
    float alpha = 1.0;
    #ifdef FUR
      // Connected soft tufts, thinning outwards; never lone pixels.
      float tuft = vnoise(vBody * 46.0) * 0.62 + vnoise(vBody * 104.0) * 0.38;
      alpha = smoothstep(vShell * 0.6 - 0.14, vShell * 0.6 + 0.14, tuft) * (1.0 - vShell * 0.6);
      if (alpha < 0.12) discard;
    #endif
    vec3 n = normalize(vNormal);
    vec3 view = normalize(cameraPosition - vWorld);
    // Cream key from the lantern, high and a little right; the hearth owns the left side, as strong as the flames are now.
    vec3 key = normalize(lampAt - vWorld + vec3(1.05, -0.35, 0.25));
    float lit_ = clamp((dot(n, key) + 0.3) / 1.3, 0.0, 1.0);
    vec3 col = mix(shade * 0.36, tone * 0.82, smoothstep(0.08, 0.92, lit_));
    col = mix(col, shine * vec3(0.86, 0.81, 0.72), smoothstep(0.74, 1.0, lit_) * 0.42);
    // Undersides sink into the saturated shade, as a stuffed toy does under a lamp.
    col = mix(col, shade * 0.5, smoothstep(0.2, -0.85, n.y) * 0.7);
    float ao = mix(0.22, 1.0, vOcclusion * vOcclusion);
    col = mix(shade * 0.24, col, ao);
    col *= 0.86 * mix(vec3(0.62, 0.66, 0.96), vec3(1.04, 0.95, 0.82), warm);
    vec3 toFire = fireAt - vWorld;
    vec3 ember = normalize(toFire);
    float hearth = fire * fire / (1.0 + dot(toFire, toFire) * 0.16);
    col += vec3(1.0, 0.33, 0.045) * pow(clamp((dot(n, ember) + 0.25) / 1.25, 0.0, 1.0), 1.5) * hearth * (0.22 + 0.32 * tone) * ao;
    float amber = smoothstep(0.0, 0.85, dot(n, normalize(vec3(-0.92, -0.1, 0.3)))) * min(fire, 1.2);
    col = mix(col, col * vec3(1.12, 0.62, 0.26) + tone * vec3(0.12, 0.02, 0.0), amber * 0.9);
    vec3 w = pow(abs(normalize(vRest)), vec3(4.0));
    w /= w.x + w.y + w.z;
    float stitch = knit(vBody.xy) * w.z + knit(vBody.zy) * w.x + knit(vBody.xz) * w.y;
    col *= 1.0 + stitch * 0.3;
    // The crests of the ripple catch the light.
    col *= 1.0 + vRipple * 0.3;
    float painted = 0.0;
    // The behind is one full round form: a soft light along its top, shade gathering underneath and at its edge.
    if (vBody.z < 0.0 && vBehind.x > 0.0) {
      vec2 round_ = (vBody.xy - vec2(0.0, seatAt.y)) / vec2(seatAt.x + seatAt.w, seatAt.w * 0.9);
      float edge_ = smoothstep(0.55, 1.05, length(round_)) * (0.55 - 0.45 * clamp(round_.y, -1.0, 1.0));
      col = mix(col, shade * 0.5, edge_ * 0.82 * vBehind.x);
      col = mix(col, shine, exp(-dot(round_ - vec2(0.0, 0.34), round_ - vec2(0.0, 0.34)) * 4.0) * 0.16 * vBehind.x);
    }
    // One seam down the middle of the behind; the tail a shade lighter than the rest.
    float seam = 1.0;
    if (vBody.z < -0.1 && vBehind.x > 0.1) {
      seam = abs(vBody.x);
      float thread = (1.0 - smoothstep(0.005, 0.012, seam)) * step(0.42, fract(vBody.y / 0.05)) * smoothstep(0.1, 0.4, vBehind.x);
      col *= 1.0 - 0.2 * (1.0 - smoothstep(0.0, 0.07, seam)) * vBehind.x;
      col = mix(col, shade * 0.55, thread * 0.75);
      painted = thread;
    }
    col = mix(col, col * 1.22 + shine * 0.06, smoothstep(0.1, 0.9, vBehind.y));
    #ifdef CAT
      // Soft tabby bands over the back and tail, a cream muzzle, chest and paws.
      float band = smoothstep(0.55, 0.9, sin(vBody.x * 15.0 + sin(vBody.y * 6.0 + vBody.z * 4.0) * 1.2));
      col *= 1.0 - band * 0.36 * smoothstep(0.2, 0.5, vBody.x) * smoothstep(-0.25, 0.1, vBody.y);
      float cream = max(1.0 - smoothstep(0.1, 0.24, length((vBody.xy - vec2(0.0, -0.2)) * vec2(0.8, 1.1))) * step(0.3, vBody.z), vPose.w);
      col = mix(col, col * vec3(1.4, 1.36, 1.2), clamp(cream, 0.0, 1.0));
    #endif
    vec3 flat_ = col;
    float near = min(drawFace(vBody, shade * 0.3, flat_, painted), seam - 0.004);
    #ifdef CAT
      vec2 m = vec2(abs(vBody.x), vBody.y - face.x + 0.11);
      if (vBody.z > 0.4) {
        float nose = 1.0 - smoothstep(0.026, 0.036, length(m * vec2(1.0, 1.5) + vec2(0.0, m.x * 0.35)));
        float whisker = 0.0;
        for (int i = -1; i <= 1; i++) {
          float line = abs(m.y + 0.04 - float(i) * 0.038 - float(i) * (m.x - 0.16) * 0.55);
          whisker = max(whisker, (1.0 - smoothstep(0.003, 0.008, line)) * smoothstep(0.15, 0.2, m.x) * (1.0 - smoothstep(0.34, 0.42, m.x)));
        }
        flat_ = mix(flat_, vec3(0.75, 0.22, 0.25), nose);
        flat_ = mix(flat_, vec3(0.9, 0.86, 0.9), whisker * 0.75);
        near = min(near, mix(1.0, 0.0, max(nose, whisker)));
      }
    #endif
    #ifdef FUR
      // The pile parts around the features so they stay crisp.
      if (near < 0.018) discard;
      col = flat_;
      col *= 0.93 + 0.14 * vShell + 0.05 * (tuft - 0.5);
    #else
      col = flat_;
      col *= 0.95;
    #endif
    float edge = pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 2.4) * (1.0 - painted);
    // Velvet sheen on the lamp side and a blue rim from the window behind.
    col += shine * edge * (0.05 + 0.22 * clamp(dot(n, key), 0.0, 1.0)) * ao;
    float rim = pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 1.6) * (1.0 - painted);
    col = mix(col, vec3(0.3, 0.42, 1.0), rim * smoothstep(-0.1, 0.8, dot(n, normalize(vec3(0.85, 0.35, -0.4)))) * 0.7);
    // Light comes through the loose wool at the outline when the flames are behind it.
    col += mix(tone, vec3(1.0, 0.5, 0.14), 0.6) * edge * clamp(dot(-view, ember) + 0.3, 0.0, 1.0) * hearth * (0.2 + 0.5 * vShell);
    // The open laptop lights the belly from below.
    vec3 toScreen = screen - vWorld;
    float lit = clamp(dot(n, normalize(toScreen)) + 0.25, 0.0, 1.0) / (1.0 + dot(toScreen, toScreen) * 22.0);
    col += vec3(0.3, 0.38, 0.95) * lit * 0.2 * (1.0 - painted);
    #ifdef CAT
      col *= dim;
    #endif
    gl_FragColor = vec4(col, alpha);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }`;

export function plushMaterial(
  character: Character,
  skeleton: Skeleton,
  face: FaceUniforms,
  light: PlushLight,
  hair: number,
  shells: number,
): ShaderMaterial {
  return new ShaderMaterial({
    uniforms: {
      tone: { value: new Color(character.base) },
      shade: { value: new Color(character.shade) },
      shine: { value: new Color(character.light) },
      hair: { value: hair },
      shells: { value: shells },
      ...skeleton.uniforms,
      ...face,
      ...light,
    },
    defines: hair > 0 ? { FUR: "" } : {},
    vertexShader: vertex,
    fragmentShader: fragment,
    ...(hair > 0 ? COVERAGE : {}),
  });
}

/** The shadow pass has to bend the same way the body does. */
export function plushDepth(skeleton: Skeleton): MeshDepthMaterial {
  const material = new MeshDepthMaterial();
  material.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, skeleton.uniforms);
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", `#include <common>\n${SKIN}`)
      .replace(
        "#include <begin_vertex>",
        "vec3 transformed = position;\n vec3 unused = vec3(0.0, 0.0, 1.0);\n skin(transformed, unused);",
      );
  };
  return material;
}

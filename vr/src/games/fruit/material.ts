// One shader for all fruit: the skin from the front, and where a blade went through, the flat wet face of
// the cut, found by following the ray from the eye back to the cut plane.
import { Color, DoubleSide, FrontSide, ShaderMaterial, Vector3, Vector4 } from "three";
import { FINISH } from "../../room/glsl";
import { FLESH_GLSL } from "./flesh";
import type { Kind } from "./kinds";
import { LIGHT, LIGHT_GLSL } from "./light";
import { noiseTexture } from "./noise";
import { SKIN_GLSL } from "./skins";

/** Openings the finale's pomegranate can carry. */
export const GASHES = 12;

const VERTEX = /* glsl */ `
  attribute float part;
  #ifdef CUT
    attribute vec4 cutA, cutB;
    varying vec4 vA, vB;
  #endif
  attribute vec3 color;
  varying vec3 vObj, vNormal, vWorld, vTone, vEye;
  varying mat3 vSpin;
  varying float vPart;
  void main() {
    mat4 world = modelMatrix;
    #ifdef USE_INSTANCING
      world = modelMatrix * instanceMatrix;
    #endif
    mat3 spin = mat3(world);
    float s2 = dot(spin[0], spin[0]);
    vec4 at = world * vec4(position, 1.0);
    vObj = position;
    vPart = part;
    vTone = color;
    vWorld = at.xyz;
    vEye = (cameraPosition - world[3].xyz) * spin / s2;
    vSpin = spin / sqrt(s2);
    vNormal = normal;
    #ifdef CUT
      vA = cutA;
      vB = cutB;
    #endif
    gl_Position = projectionMatrix * viewMatrix * at;
  }`;

const FRAGMENT = /* glsl */ `
  uniform sampler2D noise;
  uniform vec4 shape;
  uniform vec3 shape2, tone, tint, juiceTone;
  uniform float glow;
  uniform mat4 projectionMatrix;
  #ifdef GASH
    uniform vec4 gashPlane[GASH], gashAt[GASH];
    uniform float ripe;
  #endif
  #ifdef CUT
    varying vec4 vA, vB;
  #endif
  varying vec3 vObj, vNormal, vWorld, vTone, vEye;
  varying mat3 vSpin;
  varying float vPart;
  ${LIGHT_GLSL}
  ${SKIN_GLSL}
  ${FLESH_GLSL}

  const vec3 KEY = vec3(0.487, 0.73, 0.48);

  vec3 lit(vec3 albedo, vec3 n, vec3 view, float gloss, float shine, float fuzz) {
    float key = dot(n, KEY) * 0.5 + 0.5;
    vec3 sky = mix(vec3(0.14, 0.11, 0.17), vec3(0.34, 0.42, 0.66), n.y * 0.5 + 0.5);
    vec3 light = sky * 0.45 + vec3(1.05, 0.93, 0.8) * key * key * key + lanterns(vWorld, n) * 0.2;
    vec3 col = albedo * light;
    float edge = 1.0 - max(dot(n, view), 0.0);
    // The light of the night behind, which lifts every fruit off the wood.
    col += vec3(0.22, 0.34, 0.75) * edge * edge * edge * 0.3;
    col += (albedo * 1.6 + 0.12) * fuzz * edge * edge * 0.5;
    float spec = pow(max(dot(n, normalize(KEY + view)), 0.0), gloss);
    vec3 other = normalize(normalize(lampA - vWorld) + view);
    spec += pow(max(dot(n, other), 0.0), gloss) * 0.55;
    col += vec3(1.0, 0.95, 0.88) * spec * shine;
    col = mix(col, vec3(0.62, 0.8, 1.0) * (0.35 + key * 0.5), frost * (0.18 + 0.5 * edge * edge));
    return col;
  }

  #ifdef GASH
  /** The open wound of the pomegranate: rows of wet ruby seeds behind a lip of pale pith. */
  bool gashed(vec3 q, vec3 dir, inout vec3 col, vec3 view, vec3 n) {
    float deep = 0.0, lip = 0.0;
    vec3 normal = vec3(0.0, 0.0, 1.0);
    float wobble = texture2D(noise, q.xy * 5.0 + q.z * 3.0).g - 0.5;
    for (int i = 0; i < GASH; i++) {
      float open = gashAt[i].w;
      if (open <= 0.0) continue;
      vec3 pl = gashPlane[i].xyz;
      float d = abs(dot(pl, q) - gashPlane[i].w + wobble * 0.012);
      vec3 rel = q - gashAt[i].xyz;
      float along = length(rel - pl * dot(rel, pl));
      float wide = open * 0.026 * max(0.0, 1.0 - along * along / 0.022);
      if (wide <= 0.0) continue;
      float k = 1.0 - d / wide;
      if (k > deep) { deep = k; normal = pl; }
      lip = max(lip, 1.0 - (d - wide) / 0.008);
    }
    if (deep > 0.0) {
      vec3 p = q + normalize(dir) * (0.014 + 0.02 * deep);
      vec3 e1 = normalize(cross(n, normal));
      vec3 e2 = cross(n, e1);
      vec2 uv = vec2(dot(p, e1), dot(p, e2)) * 2.6 + p.z;
      vec4 aril = texture2D(noise, uv);
      // Arils: each cell of the noise a glassy red bead, dark between them.
      vec3 ruby = mix(linear(236.0, 24.0, 58.0), linear(52.0, 0.0, 10.0), smoothstep(0.25, 0.62, aril.b));
      ruby *= 0.7 + 0.6 * aril.a;
      ruby += vec3(1.0, 0.6, 0.62) * smoothstep(0.4, 0.05, texture2D(noise, uv + 0.012).b) * 0.34;
      ruby *= 0.45 + 0.75 * (1.0 - deep) + ripe * 0.35;
      col = mix(ruby, linear(255.0, 214.0, 170.0), smoothstep(0.16, 0.0, deep));
      return true;
    }
    if (lip > 0.0) col = mix(col, linear(255.0, 204.0, 150.0), smoothstep(0.35, 1.0, lip) * 0.85);
    return false;
  }
  #endif

  void main() {
    vec3 view = normalize(cameraPosition - vWorld);
    #ifdef CUT
      // A pixel in the fruit's own metres, for edges that must not crawl.
      float px = length(fwidth(vObj)) * 0.6;
      if (dot(vA.xyz, vObj) > vA.w || dot(vB.xyz, vObj) > vB.w) discard;
    #endif
    if (vPart > 0.5) {
      // Leaves and stems, lit on either side.
      vec3 n = normalize(vSpin * vNormal) * (gl_FrontFacing ? 1.0 : -1.0);
      float vein = texture2D(noise, vObj.xy * 8.0 + vObj.z * 8.0).r;
      vec3 c = vTone * (0.8 + 0.4 * vein);
      if (glow > 0.0) c = mix(c, tone, 0.8);
      gl_FragColor = vec4(lit(c, n, view, 30.0, 0.35, 0.3), 1.0);
    }
    #ifdef CUT
    else if (!gl_FrontFacing) {
      // The eye looks in through the cut: find the plane it came through.
      vec3 dir = vObj - vEye;
      float t = -1.0;
      vec4 plane = vA;
      float den = dot(vA.xyz, dir);
      if (den < 0.0) t = (vA.w - dot(vA.xyz, vEye)) / den;
      den = dot(vB.xyz, dir);
      if (den < 0.0) {
        float u = (vB.w - dot(vB.xyz, vEye)) / den;
        if (u > t) { t = u; plane = vB; }
      }
      if (t < 0.0) discard;
      vec3 q = vEye + dir * t;
      vec3 face = plane.xyz;
      float wet;
      vec3 albedo = flesh(q, face, plane.w, px, wet);
      vec3 n = vSpin * face;
      // A gently uneven wet face: its few broad highlights slide as the head or the fruit moves.
      vec3 swell = vec3(
        texture2D(noise, q.xy * 2.2 + q.z * 1.3).g,
        texture2D(noise, q.yz * 2.2 + q.x * 1.7 + 0.37).g,
        texture2D(noise, q.zx * 2.2 + q.y * 1.9 + 0.71).g
      ) - 0.5;
      vec3 bent = normalize(n + swell * 1.3 * wet);
      // Brighter than lit: light seems to sit in the flesh.
      vec3 col = albedo * (0.5 + 0.34 * max(dot(n, KEY), 0.0) + 0.08 * lanterns(vWorld, n));
      #if FLESH == 2
        // The hollow of the nut: follow the ray on to the far side of the shell inside.
        float inner = shape.x * 0.6;
        vec3 d = normalize(dir);
        float b = dot(q, d);
        float disc = b * b - dot(q, q) + inner * inner;
        if (length(q) < inner && disc > 0.0) {
          vec3 p = q + d * (sqrt(disc) - b);
          vec3 back = vSpin * (-normalize(p));
          float well = clamp(dot(back, KEY) * 0.6 + 0.45, 0.0, 1.0);
          float depthIn = clamp((inner - length(q)) / 0.012, 0.0, 1.0);
          col = albedo * (0.3 + 0.75 * well) * mix(1.0, 0.8, depthIn) + pow(max(dot(back, normalize(KEY + view)), 0.0), 50.0) * 0.5;
          bent = back;
          wet = 0.3;
        }
      #endif
      float spec = pow(max(dot(bent, normalize(KEY + view)), 0.0), 22.0);
      spec += pow(max(dot(bent, normalize(normalize(lampA - vWorld) + view)), 0.0), 30.0) * 0.6;
      spec += pow(max(dot(bent, normalize(normalize(lampB - vWorld) + view)), 0.0), 30.0) * 0.6;
      float shine = smoothstep(0.45, 1.25, spec);
      col += vec3(1.0, 0.97, 0.92) * shine * 0.22 * wet;
      col += vec3(1.0, 0.75, 0.3) * gold * shine * 0.7;
      col = mix(col, vec3(0.62, 0.8, 1.0), frost * 0.22);
      // The depth stays that of the far skin: seen from the kept side the near skin must win.
      gl_FragColor = vec4(col, 1.0);
    }
    #endif
    else {
      float gloss, shine, fuzz;
      vec3 bent = normalize(vNormal);
      vec3 albedo = skin(vObj, bent, gloss, shine, fuzz);
      vec3 n = normalize(vSpin * bent);
      vec3 col = lit(albedo, n, view, gloss, shine, fuzz);
      col += vec3(1.0, 0.72, 0.25) * gold * smoothstep(0.55, 0.85, texture2D(noise, vObj.xy * 3.0 + vObj.z * 2.0 + time * 0.2).g) * 0.7;
      #ifdef GASH
        col += tone * ripe * (0.35 + 0.35 * sin(time * 22.0));
        vec3 inside = col;
        if (gashed(vObj, vObj - vEye, inside, view, normalize(vNormal))) col = inside + vec3(0.03, 0.0, 0.0);
        else col = inside;
      #endif
      gl_FragColor = vec4(col, 1.0);
    }
    ${FINISH}
  }`;

const srgb = (hex: number): Color => new Color(hex);

export function fruitMaterial(kind: Kind, mode: "whole" | "cut" | "gash"): ShaderMaterial {
  return new ShaderMaterial({
    uniforms: {
      ...LIGHT,
      noise: { value: noiseTexture() },
      shape: { value: new Vector4(kind.r, kind.h, kind.blunt, kind.taper) },
      shape2: { value: new Vector3(kind.bend, 0, 0) },
      tone: { value: srgb(kind.tone) },
      tint: { value: srgb(kind.tint) },
      juiceTone: { value: srgb(kind.juice) },
      glow: { value: kind.glow },
      ...(mode === "gash"
        ? {
            gashPlane: { value: Array.from({ length: GASHES }, () => new Vector4()) },
            gashAt: { value: Array.from({ length: GASHES }, () => new Vector4()) },
            ripe: { value: 0 },
          }
        : {}),
    },
    defines: {
      SKIN: kind.skin,
      FLESH: kind.flesh,
      ...(mode === "cut" ? { CUT: "" } : mode === "gash" ? { GASH: GASHES } : {}),
    },
    side: mode === "gash" ? FrontSide : DoubleSide,
    vertexShader: VERTEX,
    fragmentShader: FRAGMENT,
  });
}

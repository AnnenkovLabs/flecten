// How a cube is drawn: dark lacquer in the hand's colour, luminous edges, a white-hot arrow, and, once
// cut, a glowing inner face that cools while the half burns away.
import { FINISH } from "../room/glsl";

export const VERTEX = /* glsl */ `
  attribute vec4 slice;
  attribute vec4 mark;
  varying vec3 vAt, vFace, vTone, vNormal, vView, vEye;
  varying vec4 vSlice, vMark;
  varying vec2 vUv;
  void main() {
    mat4 world = modelMatrix * instanceMatrix;
    vec4 at = world * vec4(position, 1.0);
    vAt = position;
    vFace = normal;
    vNormal = mat3(world) * normal;
    vView = cameraPosition - at.xyz;
    // The eye in the cube's own space, to find the flat face of a cut.
    vEye = (transpose(mat3(world)) * (cameraPosition - world[3].xyz)) / max(dot(world[0].xyz, world[0].xyz), 0.000001);
    // The saturated light of the felt colour it stands for.
    vec3 tone = pow(instanceColor, vec3(1.5));
    vTone = tone / max(max(tone.r, tone.g), max(tone.b, 0.001));
    vSlice = slice;
    vMark = mark;
    vUv = uv;
    gl_Position = projectionMatrix * viewMatrix * at;
  }`;

/**
 * `mark` is the arrow's angle, 1 for a dot, 1 golden or -1 missed, and how far a half has burnt, 0 for a
 * whole cube. A half has its age where the angle was.
 */
export const FRAGMENT = /* glsl */ `
  uniform sampler2D map;
  varying vec3 vAt, vFace, vTone, vNormal, vView, vEye;
  varying vec4 vSlice, vMark;
  varying vec2 vUv;
  const float HALF = 0.2;

  float box2(vec2 p, vec2 h) {
    vec2 d = abs(p) - h;
    return max(d.x, d.y);
  }
  float hash(vec3 p) { return fract(sin(dot(p, vec3(12.99, 78.23, 37.72))) * 43758.5453); }
  float noise(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
      mix(mix(hash(i), hash(i + vec3(1, 0, 0)), f.x), mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), f.x), f.y),
      mix(mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), f.x), mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), f.x), f.y),
      f.z);
  }

  void main() {
    float side = dot(vSlice.xyz, vAt) - vSlice.w;
    if (side < 0.0) discard;
    float burnt = vMark.w;
    float ember = 0.0;
    if (burnt > 0.0) {
      // It is eaten away in patches, and the eaten edge burns.
      float left = noise(vAt * 24.0) * 0.7 + noise(vAt * 60.0) * 0.3 - smoothstep(0.2, 1.0, burnt) * 0.92;
      if (left < 0.0) discard;
      // A golden one is bright already: its burning edge is faint.
      ember = (1.0 - smoothstep(0.0, 0.1, left)) * smoothstep(0.2, 0.3, burnt) * (1.0 - 0.65 * max(vMark.z, 0.0));
    }
    vec3 col;
    if (!gl_FrontFacing) {
      // Looking into an open half: draw the flat face of the cut where the eye would meet it.
      vec3 way = vAt - vEye;
      float reach = dot(vSlice.xyz, way);
      vec3 cap = vEye + way * ((vSlice.w - dot(vSlice.xyz, vEye)) / (abs(reach) > 0.0001 ? reach : 0.0001));
      vec3 q = abs(cap) / HALF;
      // Yellow-hot at the heart, the cube's own colour round it, a darker rim at the outline.
      float rim = smoothstep(0.74, 0.97, max(q.x, max(q.y, q.z)));
      float out_ = length(cap - vSlice.xyz * vSlice.w) / (HALF * 1.2) + (noise(cap * 23.0) - 0.5) * 0.25;
      col = mix(vTone * vec3(1.0, 2.3, 1.3), vTone * vec3(0.95, 0.75, 0.8), smoothstep(0.15, 0.85, out_));
      col = mix(col, vTone * 0.2, rim);
      col *= 0.2 + 0.9 * exp(-burnt * 2.6);
    } else {
      vec3 n = normalize(vNormal);
      vec3 v = normalize(vView);
      vec3 r = reflect(-v, n);
      float gold = max(vMark.z, 0.0);
      // Deep lacquer, lighter on top, with two crisp highlights.
      col = vTone * (0.035 + 0.075 * max(n.y, 0.0) + 0.02 * max(n.z, 0.0) + 0.2 * gold);
      col += vec3(1.0, 0.95, 0.9) * pow(max(dot(r, normalize(vec3(-0.35, 0.75, 0.55))), 0.0), 70.0) * 1.3;
      col += vec3(0.7, 0.8, 1.0) * pow(max(dot(r, normalize(vec3(0.75, 0.25, 0.6))), 0.0), 28.0) * 0.3;
      col += vTone * pow(1.0 - abs(dot(n, v)), 4.0) * 0.35;

      // The second largest of the three tells how near an edge this is.
      vec3 a = abs(vAt) / HALF;
      float second = max(min(a.x, a.y), min(max(a.x, a.y), a.z));
      // The edges shine back into the lacquer.
      col += vTone * smoothstep(0.35, 0.8, second) * 0.1;
      float soft = fwidth(second);
      float edge = smoothstep(0.79 - soft, 0.87, second);
      col = mix(col, vTone * 1.25 + 0.03, edge);
      col += vec3(0.55) * smoothstep(0.885, 0.93, second) * (1.0 - smoothstep(0.94, 0.985, second));

      // A fine satin ribbon round the sides.
      if (abs(vFace.z) < 0.5) {
        float ribbon = 1.0 - smoothstep(0.007, 0.01, abs(vAt.z + 0.045));
        float sheen = pow(max(dot(r, normalize(vec3(0.1, 0.8, 0.6))), 0.0), 6.0);
        col = mix(col, (vTone * 0.5 + 0.12 + sheen * 0.5) * (0.6 + 0.5 * texture2D(map, vUv * 3.0).r), ribbon);
      }

      if (burnt == 0.0 && vFace.z > 0.9 && vAt.z > 0.15) {
        vec2 p = vAt.xy / HALF;
        float d;
        if (vMark.y > 0.5) d = length(p) - 0.34;
        else {
          vec2 way = vec2(sin(vMark.x), -cos(vMark.x));
          vec2 q = vec2(dot(p, vec2(-way.y, way.x)), dot(p, way));
          // A broad head with a notch, and a short tail.
          float head = max(abs(q.x) * 0.62 + (q.y - 0.7) * 0.78, -(q.y - abs(q.x) * 0.2 + 0.02));
          d = min(head, box2(q - vec2(0.0, -0.3), vec2(0.17, 0.36)));
        }
        float fine = fwidth(d) * 0.75;
        col += vTone * exp(-max(d, 0.0) * 8.0) * 0.55;
        col = mix(col, vec3(1.8, 1.75, 1.7), 1.0 - smoothstep(-fine, fine, d));
      }
      // A missed one goes dark as it passes, a half within a few frames: only its hot face stays lit.
      col *= 1.0 + min(vMark.z, 0.0) * 0.86;
      if (burnt > 0.0) col *= mix(0.5, 0.05, clamp(vMark.x / 0.08, 0.0, 1.0));
    }
    col = mix(col, vTone * vec3(1.3, 2.4, 1.4) + vec3(0.12, 0.08, 0.02), ember);
    gl_FragColor = vec4(col, 1.0);
    ${FINISH}
  }`;

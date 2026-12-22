out vec4 fragColor;

uniform vec2 uRes;
uniform float uExtent;     // world half-extent of the canvas; the body fills about [-1, 1]
uniform int uShape;
uniform vec3 uRot;         // yaw, pitch, roll
uniform vec2 uPos;
uniform vec2 uSquash;      // vertical, horizontal (about the floor of the body)
uniform vec3 uBase;
uniform vec3 uShade;
uniform vec3 uLight;
uniform vec4 uBody;        // half thickness, rounding radius, middle bulge, silhouette darkening
uniform vec4 uFace;        // centre x, centre y, half gap between the eyes, eye size
uniform vec4 uEyes;        // gaze x, gaze y, lid closure, sleep
uniform vec2 uStyle;       // detail 0..1, eye boost

const vec3 KEY = vec3(-0.5, 0.66, 0.56);
const vec3 EYE = vec3(0.045, 0.035, 0.125);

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

mat3 rotation() {
  float cy = cos(uRot.x), sy = sin(uRot.x), cx = cos(uRot.y), sx = sin(uRot.y), cz = cos(uRot.z), sz = sin(uRot.z);
  mat3 ry = mat3(cy, 0, -sy, 0, 1, 0, sy, 0, cy);
  mat3 rx = mat3(1, 0, 0, 0, cx, sx, 0, -sx, cx);
  mat3 rz = mat3(cz, sz, 0, -sz, cz, 0, 0, 0, 1);
  return rz * rx * ry;
}

// A soft cushion: the outline is extruded, rounded and thickest in the middle.
float body(vec3 p) {
  float r = uBody.y;
  float h = max(uBody.x - r, 0.0) + uBody.z * exp(-dot(p.xy, p.xy) * 1.4);
  vec2 w = vec2(shape2(uShape, p.xy), abs(p.z) - h);
  return min(max(w.x, w.y), 0.0) + length(max(w, 0.0)) - r;
}
vec3 normalAt(vec3 p) {
  const vec2 e = vec2(0.012, 0.0);
  return normalize(vec3(body(p + e.xyy) - body(p - e.xyy), body(p + e.yxy) - body(p - e.yxy), body(p + e.yyx) - body(p - e.yyx)));
}

float ellipseMask(vec2 p, vec2 c, vec2 r, float soft) {
  float d = (length((p - c) / r) - 1.0) * min(r.x, r.y);
  return 1.0 - smoothstep(-soft, soft, d);
}
// Closed eye: a short thick curve like the bottom of a circle.
float sleepMask(vec2 p, vec2 c, float s, float soft) {
  vec2 q = p - c - vec2(0.0, 0.06 * s);
  float d = abs(length(q) - 0.115 * s) - 0.026 * s;
  d = max(d, q.y + 0.014 * s);
  return 1.0 - smoothstep(-soft, soft, d);
}
// x: ink of the two eyes, y: a tiny soft highlight on them.
vec2 eyesAt(vec2 p, float soft) {
  vec2 m = vec2(0.0);
  float size = uFace.w * uStyle.y;
  vec2 gaze = uEyes.xy * vec2(0.075, 0.06);
  vec2 r = vec2(0.088, 0.142) * size;
  r.y = max(r.y * (1.0 - 0.9 * uEyes.z), 0.014);
  for (int i = 0; i < 2; i++) {
    vec2 c = uFace.xy + gaze + vec2(i == 0 ? -uFace.z : uFace.z, 0.0);
    float open = ellipseMask(p, c, r, soft);
    float shut = sleepMask(p, c, size, soft);
    m.x = max(m.x, mix(open, shut, uEyes.w));
    float spark = ellipseMask(p, c + r * vec2(-0.28, 0.42), r * 0.2, soft * 2.0 + r.x * 0.12);
    m.y = max(m.y, spark * (1.0 - uEyes.w) * (1.0 - uEyes.z) * smoothstep(0.35, 0.6, uStyle.x));
  }
  return m;
}

void main() {
  vec2 w = (gl_FragCoord.xy - 0.5 * uRes) / (0.5 * uRes.y) * uExtent;
  float px = 2.0 * uExtent / uRes.y;           // world size of one pixel
  mat3 rot = rotation();
  vec3 inv = vec3(1.0 / uSquash.y, 1.0 / uSquash.x, 1.0 / uSquash.y);
  vec3 pivot = vec3(0.0, -0.9, 0.0);
  // Ray in body space (orthographic camera looking down -z).
  vec3 o = (vec3(w - uPos, 2.2)) * rot;
  vec3 dir = vec3(0.0, 0.0, -1.0) * rot;
  o = (o - pivot) * inv + pivot;
  dir *= inv;
  float dl = length(dir);
  dir /= dl;

  float t = 0.0, dmin = 1e3, tmin = 0.0, d = 0.0;
  bool hit = false;
  for (int i = 0; i < 44; i++) {
    d = body(o + dir * t) * 0.8;
    if (d < dmin) { dmin = d; tmin = t; }
    if (d < 0.0015) { hit = true; break; }
    t += d;
    if (t > 4.6) break;
  }
  float edgeD = hit ? 0.0 : dmin / 0.8;
  vec3 pb = o + dir * (hit ? t : tmin);                 // point in body space
  // Short uneven hairs stand out of the silhouette; the small sizes keep a crisp edge.
  float ang = atan(pb.y, pb.x);
  float strand = vnoise(vec3(ang * 38.0, 1.7, pb.z * 2.0)) * (0.55 + 0.9 * vnoise(vec3(ang * 97.0, 4.1, 0.0)));
  float hairLen = 0.03 * uStyle.x * (0.15 + 1.2 * strand * strand);
  float core = 1.0 - smoothstep(px * 0.15, px * 0.85, edgeD);
  float hairs = (1.0 - smoothstep(0.0, max(hairLen, px * 0.01), edgeD)) * step(px * 0.8, hairLen);
  float alpha = max(core, hairs * 0.8);
  if (alpha < 0.004) { fragColor = vec4(0.0); return; }

  vec3 nb = normalAt(pb);
  vec3 n = normalize(rot * (nb * inv));                 // world normal
  vec3 key = normalize(KEY);
  vec3 view = vec3(0.0, 0.0, 1.0);
  float ao = 0.0;
  for (int i = 0; i < 3; i++) {
    float h = 0.05 + 0.11 * float(i);
    ao += (h - body(pb + nb * h)) / (1.0 + float(i));
  }
  ao = clamp(1.0 - ao * 1.9, 0.0, 1.0);

  // Soft, broad light with deep shadows of the same hue.
  float wrap = clamp((dot(n, key) + 0.55) / 1.55, 0.0, 1.0);
  vec3 col = mix(uShade, uBase, smoothstep(0.0, 0.78, wrap));
  col = mix(col, uLight, smoothstep(0.62, 1.0, wrap) * 0.42);
  col = mix(uShade * 0.5, col, mix(0.3, 1.0, ao));
  // Fine combed fibres: streaks run outward from the middle.
  float radial = length(pb.xy);
  float fibre = vnoise(vec3(ang * 90.0, radial * 14.0, pb.z * 16.0)) * 0.5 + vnoise(vec3(ang * 210.0, radial * 22.0, pb.z * 30.0)) * 0.5;
  col *= 1.0 + (fibre - 0.5) * 0.13 * uStyle.x;
  float edge = pow(1.0 - clamp(n.z, 0.0, 1.0), 2.0);
  vec3 tint = mix(uBase, uLight, 0.45);
  // Velvet sheen on the lit side and a soft rim from the lower right, as if lit in a dark room.
  col += uLight * edge * (0.08 + 0.26 * clamp(dot(n.xy, vec2(-0.6, 0.6)) + 0.4, 0.0, 1.0)) * (0.65 + 0.7 * fibre);
  col += tint * edge * smoothstep(0.0, 0.85, dot(n.xy, vec2(0.68, -0.73))) * 0.62;
  col -= uBody.w * edge * 0.35;
  col = mix(col, tint, hairs * (1.0 - core) * 0.45);

  // Face, projected onto the body so it turns and flattens with it.
  float face = smoothstep(0.1, 0.4, nb.z) * step(0.0, pb.z);
  vec2 eyes = eyesAt(pb.xy, px * 0.8 + 0.006) * face;
  col = mix(col, EYE, eyes.x);
  col = mix(col, vec3(0.92, 0.9, 1.0), eyes.y * 0.75);
  fragColor = vec4(col * alpha, alpha);
}

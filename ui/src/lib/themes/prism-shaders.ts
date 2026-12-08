// WebGL2 GLSL ES 3.00 shader sources and link helper for Obsidian Prism's optical backdrop.

export const PRISM_VERT_SRC = `#version 300 es
void main() {
  vec2 corner = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}`;

export const PRISM_HORIZON_FRAG_SRC = `#version 300 es
precision mediump float;
uniform highp vec2 uRes;
uniform float uDpr;
uniform highp float uTime;
uniform float uReach;
uniform float uIntensity;
uniform float uPresence;
uniform float uPrism;
out vec4 outColor;

float hash(highp vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
float ign(highp vec2 p) {
  return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715))));
}
float noise(highp vec2 p) {
  highp vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(
    mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
    mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
    u.y
  );
}
float fbm(highp vec2 p) {
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
  return v;
}
float fbm3(highp vec2 p) {
  float v = 0.0625, a = 0.5;
  for (int i = 0; i < 3; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
  return v;
}
float halftone(highp vec2 px, highp vec2 res, float y, highp float t, float cell, float msk) {
  float persp = 1.0 / (0.55 + y);
  highp vec2 g = vec2((px.x - res.x * 0.5) * persp, res.y * log(0.55 + y));
  g.y += 10.0 * sin(g.x * 0.007 + t * 0.42) + 3.2 * sin(g.x * 0.019 - t * 0.28) - t * 1.5;
  vec2 c = fract(g / cell) - 0.5;
  float dist = length(c);
  float aa = clamp(fwidth(dist) * 1.15, 0.035, 0.14);
  float r = 0.08 + 0.16 * msk;
  return (1.0 - smoothstep(r - aa, r + aa * 0.35, dist)) * msk;
}
const float INV_FIELD_NORM = 1.1304178;
const vec3 DEEP_SPACE_BLUE = vec3(0.059, 0.090, 0.227);
const vec3 ZENITH_BLUE = vec3(0.192, 0.525, 1.000);
const vec3 SKY_BLUE = vec3(0.361, 0.776, 0.988);
const vec3 HAZE_BLUE = vec3(0.733, 0.886, 1.000);
const vec3 PRISM_COBALT = vec3(0.259, 0.522, 0.957);
const vec3 PRISM_IRIS = vec3(0.608, 0.447, 0.796);
highp float sf(highp float t) { return smoothstep(0.0, 1.0, fract(t)); }
highp vec3 lmix(highp vec3 a, highp vec3 b, highp float f) {
  return sqrt(max(mix(a * a, b * b, clamp(f, 0.0, 1.0)), vec3(0.0)));
}
highp vec3 blueLoop(highp float x) {
  highp float t = fract(x) * 4.0, f = sf(t);
  highp vec3 mid = lmix(DEEP_SPACE_BLUE, ZENITH_BLUE, 0.84);
  highp vec3 hi = lmix(SKY_BLUE, HAZE_BLUE, 0.35);
  return t < 1.0 ? lmix(ZENITH_BLUE, mid, f)
    : t < 2.0 ? lmix(mid, SKY_BLUE, f)
    : t < 3.0 ? lmix(SKY_BLUE, hi, f)
    : lmix(hi, ZENITH_BLUE, f);
}
highp vec3 prismLoop(highp float x) {
  highp float t = fract(x) * 7.0, f = sf(t);
  highp vec3 cr = vec3(0.94, 0.40, 0.48), am = vec3(0.95, 0.64, 0.32);
  return t < 1.0 ? lmix(PRISM_COBALT, PRISM_IRIS, f)
    : t < 2.0 ? lmix(PRISM_IRIS, cr, f)
    : t < 3.0 ? lmix(cr, am, f)
    : t < 4.0 ? lmix(am, cr, f)
    : t < 5.0 ? lmix(cr, PRISM_IRIS, f)
    : t < 6.0 ? lmix(PRISM_IRIS, SKY_BLUE, f)
    : lmix(SKY_BLUE, PRISM_COBALT, f);
}
void main() {
  highp vec2 uv = gl_FragCoord.xy / max(uRes, vec2(1.0));
  float reach = max(uReach, 0.01);
  highp float y = uv.y / reach;
  highp float yCut = y - 0.25;
  if (yCut > 1.6) { outColor = vec4(0.0); return; }
  highp float topFeather = 1.0 - smoothstep(1.15, 1.58, yCut);
  highp float t = uTime;
  highp float waveA = sin(uv.x * 5.2 - t * 0.68);
  highp float waveB = sin(uv.x * 8.6 + t * 0.46 + 1.4);
  highp float curtain = 0.5 + 0.32 * waveA + 0.18 * waveB;
  highp float xEdge = mix(0.35, 1.0, smoothstep(0.0, 0.3, uv.x) * (1.0 - smoothstep(0.7, 1.0, uv.x)));
  highp float jutWave = (waveA * 0.65 + waveB * 0.35) * 0.24;
  highp vec2 px = gl_FragCoord.xy / max(uDpr, 0.5);
  highp vec2 res = uRes / max(uDpr, 0.5);
  highp vec2 p = (px - res * 0.5) / max(res.y, 1.0);
  highp vec2 q = p + 0.09 * vec2(fbm3(p * 2.0 + vec2(t * 0.16, 0.0)), fbm3(p * 2.0 + vec2(3.1, -t * 0.13))) - 0.045;
  highp float jut = (fbm3(vec2(px.x / 220.0 + t * 0.18, t * 0.11)) - 0.5) * 0.68 + jutWave;
  highp float h = max(y + 0.36 * jut + 0.11 * (fbm3(vec2(px.x / 90.0 - t * 0.21, t * 0.14 + 3.0)) - 0.5), 0.0);
  highp float glow = exp(-h * h * 4.0) * (0.76 + 0.42 * curtain) * xEdge;
  if (glow * topFeather < 0.0008) { outColor = vec4(0.0); return; }
  highp float basePhase = px.x / max(res.x, 1.0) * 0.9 + t * 0.15 + 0.22 * fbm3(q * 1.5);
  highp vec3 base = blueLoop(basePhase);
  highp float n = fbm(q * 3.0 + t * 0.16);
  float field = (1.0 - exp(-1.8 * glow * (0.75 + 0.45 * n))) * INV_FIELD_NORM;
  vec3 dotPrismTint = vec3(0.0);
  float dotPrismMix = 0.0;
  if (uPrism > 0.0001) {
    float pPhase = uv.x * 1.18 - t * 0.18 + 0.28 * fbm3(q * 2.1 + vec2(0.0, t * 0.12)) + 0.14 * y;
    vec3 pCol = prismLoop(pPhase);
    float wing = smoothstep(0.04, 0.34, field) * (1.0 - 0.18 * smoothstep(0.76, 0.99, field));
    float caustics = 0.62 + 0.38 * smoothstep(-0.24, 0.26, jut);
    base = mix(base, pCol, clamp(uPrism * 1.45, 0.0, 1.0)) * (0.86 + 0.28 * wing * caustics);
    dotPrismTint = pCol;
    dotPrismMix = clamp(uPrism * 1.25 * (0.45 + 0.55 * caustics), 0.0, 0.78);
  }
  float hot = 0.75 * smoothstep(0.65, 1.0, field);
  field *= topFeather;
  float band = smoothstep(0.3, 0.55, field) * (1.0 - smoothstep(0.7, 0.98, field));
  float dotMsk = clamp(band * 0.85 * smoothstep(0.12, 0.32, -jut), 0.0, 1.0);
  float dA = dotMsk > 0.001 ? halftone(px, res, uv.y, t, 7.0, dotMsk) : 0.0;
  float grain = hash(px + fract(t * 7.0) * 91.0) - 0.5;
  vec3 fill = base * (1.0 + 0.28 * hot) * mix(0.92, 1.24, uIntensity);
  vec3 c = fill + grain * 0.024;
  vec3 dc = min(fill * 1.6, 1.0);
  if (dotPrismMix > 0.0001) dc = mix(dc, min(dotPrismTint * 1.22 + 0.08, 1.0), dotPrismMix);
  float breathMod = mix(0.68, 1.24, clamp(uIntensity, 0.0, 1.0));
  float a = clamp(field * 0.56 * breathMod * uPresence, 0.0, 1.0);
  float da = clamp(dA * sqrt(a) * 0.78, 0.0, 1.0);
  highp float outAlpha = clamp(a + da * (1.0 - a), 0.0, 1.0);
  highp vec3 premulRgb = clamp(c, 0.0, 1.0) * a * (1.0 - da) + clamp(dc, 0.0, 1.0) * da;
  if (outAlpha > 0.0006) {
    highp vec2 dp = gl_FragCoord.xy + fract(t * 1.7) * vec2(37.0, 19.0);
    highp vec3 d3 = vec3(
      ign(dp) - ign(dp.yx + vec2(11.3, 27.1)),
      ign(dp + vec2(17.1, 31.7)) - ign(dp.yx + vec2(43.9, 7.3)),
      ign(dp + vec2(53.3, 13.9)) - ign(dp.yx + vec2(29.7, 61.1))
    );
    highp float dF = smoothstep(0.0006, 0.008, outAlpha);
    outAlpha = clamp(outAlpha + d3.x * (0.85 / 255.0) * dF, 0.0, 1.0);
    premulRgb = clamp(premulRgb + d3 * (1.15 / 255.0) * dF, vec3(0.0), vec3(outAlpha));
  }
  outColor = clamp(vec4(premulRgb, outAlpha), 0.0, 1.0);
}`;

export const PRISM_FIELD_FRAG_SRC = `#version 300 es
precision mediump float;
uniform sampler2D cells;
uniform sampler2D atlas;
uniform highp vec2 size;
uniform vec2 grid;
uniform highp vec2 cellPixels;
uniform highp vec2 atlasCell;
uniform float glyphCount;
uniform vec3 ink;
uniform vec3 wave;
uniform highp vec4 aura;
uniform float auraPhase;
uniform highp vec4 neb0;
uniform highp vec4 neb1;
uniform highp vec4 neb2;
uniform vec4 nebOpt;
uniform highp vec4 idleParams;
uniform highp vec4 idleMetrics;
out vec4 color;

vec3 spectrum(float t) {
  float f = fract(t) * 4.0;
  vec3 s0 = vec3(0.259, 0.522, 0.957);
  vec3 s1 = vec3(0.608, 0.447, 0.796);
  vec3 s2 = vec3(0.918, 0.263, 0.208);
  vec3 s3 = vec3(0.984, 0.737, 0.016);
  vec3 a = mix(s0, s1, clamp(f, 0.0, 1.0));
  vec3 b = mix(a, s2, clamp(f - 1.0, 0.0, 1.0));
  vec3 c = mix(b, s3, clamp(f - 2.0, 0.0, 1.0));
  return mix(c, s0, clamp(f - 3.0, 0.0, 1.0));
}
float hash2(highp vec2 p) {
  highp vec2 q = fract(p * vec2(0.1031, 0.1030));
  q += dot(q, q.yx + 33.33);
  return fract((q.x + q.y) * q.x);
}
float vNoise(highp vec2 p) {
  highp vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(
    mix(hash2(i), hash2(i + vec2(1.0, 0.0)), u.x),
    mix(hash2(i + vec2(0.0, 1.0)), hash2(i + vec2(1.0, 1.0)), u.x),
    u.y
  );
}
float fNoise(highp vec2 p) {
  return (vNoise(p) * 4.0 + vNoise(p * 2.1 + vec2(7.0, 3.0)) * 2.0 + vNoise(p * 4.3 + vec2(13.0, 11.0))) * (1.0 / 7.0);
}
void main() {
  highp vec2 position = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y);
  highp vec2 cell = min(floor(position / cellPixels), grid - 1.0);
  vec4 data = texelFetch(cells, ivec2(cell), 0);
  if (data.g <= 0.0) { color = vec4(0.0); return; }
  highp vec2 local = position - cell * cellPixels;
  float glyph = floor(data.r * 255.0 + 0.5);
  highp vec2 inAtlas = vec2(glyph * atlasCell.x + local.x * atlasCell.x / cellPixels.x, local.y * atlasCell.y / cellPixels.y);
  float coverage = texture(atlas, inAtlas / vec2(glyphCount * atlasCell.x, atlasCell.y)).a;
  if (coverage <= 0.001) { color = vec4(0.0); return; }
  vec3 rgb = mix(ink, wave, data.b);
  float alpha = data.g;
  if (data.b <= 0.001) {
    highp vec2 cssPos = (cell + 0.5) * idleMetrics.xy;
    float cNoise = fNoise(vec2((cssPos.x + idleParams.x) * idleMetrics.z, cssPos.y * idleMetrics.z));
    float cCloud = 0.22 + 0.78 * smoothstep(0.56, 0.78, cNoise);
    float bPhase = fNoise(cssPos * idleMetrics.w + vec2(53.0, 71.0)) * 10.681415;
    float breath = 1.0 - 0.14 * (1.0 + idleParams.y * cos(bPhase) + idleParams.z * sin(bPhase));
    alpha *= cCloud * breath;
    if (alpha < 0.008) { color = vec4(0.0); return; }
  }
  float packed = floor(data.a * 255.0 + 0.5);
  float level = floor(packed / 32.0);
  float prismAmt = level / 7.0;
  float hue = (packed - level * 32.0) / 32.0;
  float wAura = 0.0;
  vec3 auraRgb = vec3(0.259, 0.522, 0.957);
  if (aura.w > 0.001) {
    vec2 rel = position - aura.xy;
    float ar = max(1.0, aura.z);
    float d2 = dot(rel, rel);
    if (d2 < ar * ar) {
      float rNorm = sqrt(d2) / ar;
      float u = 1.0 - rNorm;
      float s = u * u * (3.0 - 2.0 * u);
      wAura = s * (0.35 + 0.65 * s);
      auraRgb = spectrum(atan(rel.y, rel.x) / 6.2831853 + 0.5 - rNorm * 0.45 + auraPhase);
    }
  }
  float wNeb = 0.0;
  vec3 nebAcc = vec3(0.0);
  for (int i = 0; i < 3; i++) {
    vec4 nb = i == 0 ? neb0 : (i == 1 ? neb1 : neb2);
    float nh = i == 0 ? nebOpt.x : (i == 1 ? nebOpt.y : nebOpt.z);
    if (nb.w > 0.001) {
      vec2 nr = position - nb.xy;
      float rad = max(1.0, nb.z);
      float nd2 = dot(nr, nr);
      if (nd2 < rad * rad) {
        float rn = sqrt(nd2) / rad;
        float u = 1.0 - rn;
        float s = u * u * (3.0 - 2.0 * u);
        float wi = s * (0.30 + 0.70 * s) * nb.w;
        wNeb += wi;
        nebAcc += spectrum(nh + (atan(nr.y, nr.x) / 6.2831853) * 0.22 - rn * 0.26) * wi;
      }
    }
  }
  vec3 nebRgb = wNeb > 0.0001 ? nebAcc / wNeb : vec3(0.259, 0.522, 0.957);
  float wNebC = min(1.0, wNeb);
  float auraT = wAura * 0.48 * aura.w;
  float prismT = prismAmt * 0.68 * (0.88 + 0.12 * wAura);
  float nebT = wNebC * nebOpt.w;
  float total = auraT + prismT + nebT;
  if (wAura > 0.0 || wNebC > 0.0) alpha = min(1.0, alpha * (1.0 + 0.78 * wAura * aura.w + 1.08 * wNebC));
  if (total > 0.0001) {
    rgb = mix(rgb, (auraRgb * auraT + spectrum(hue) * prismT + nebRgb * nebT) / total, min(0.74, total));
  }
  float a = clamp(alpha * coverage, 0.0, 1.0);
  color = vec4(rgb * a, a);
}`;

export function linkPrismProgram(gl: WebGL2RenderingContext, fragSrc: string): WebGLProgram | null {
  const compile = (type: number, src: string): WebGLShader | null => {
    const sh = gl.createShader(type);
    if (!sh) return null;
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      gl.deleteShader(sh);
      return null;
    }
    return sh;
  };
  const vs = compile(gl.VERTEX_SHADER, PRISM_VERT_SRC);
  const fs = compile(gl.FRAGMENT_SHADER, fragSrc);
  if (!vs || !fs) return null;
  const prog = gl.createProgram();
  if (!prog) return null;
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    gl.deleteProgram(prog);
    return null;
  }
  return prog;
}

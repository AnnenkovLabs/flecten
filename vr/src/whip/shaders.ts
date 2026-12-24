/** Suede, plait and brass, lit by the fire and the lamp so that edges catch light. */
export const LIGHT = /* glsl */ `
  uniform vec3 fire;
  uniform vec3 lamp;
  vec3 shade(vec3 albedo, vec3 n, vec3 world, float sheen, float gloss) {
    vec3 v = normalize(cameraPosition - world);
    vec3 f = normalize(fire - world);
    vec3 l = normalize(lamp - world);
    float warm = clamp(dot(n, f) * 0.5 + 0.5, 0.0, 1.0);
    float top = clamp(dot(n, l) * 0.6 + 0.4, 0.0, 1.0);
    vec3 lit = vec3(0.14, 0.12, 0.2) + vec3(1.0, 0.82, 0.66) * top * top * 0.66 + vec3(1.0, 0.46, 0.17) * warm * warm * 0.42
      + vec3(0.42, 0.36, 0.44) * max(dot(n, v), 0.0) * 0.35;
    float graze = pow(1.0 - abs(dot(n, v)), 2.5);
    vec3 tone = albedo * lit;
    tone += (albedo * 0.7 + 0.012) * graze * sheen * vec3(1.0, 0.72, 0.55);
    tone += vec3(1.0, 0.42, 0.12) * graze * graze * max(dot(n, f) + 0.4, 0.0) * 0.32 * sheen;
    tone += gloss * (vec3(1.0, 0.86, 0.6) * pow(max(dot(n, normalize(l + v)), 0.0), 40.0)
      + vec3(1.0, 0.55, 0.25) * pow(max(dot(n, normalize(f + v)), 0.0), 16.0) * 0.7);
    return tone;
  }
`;

export const STRAP_VERTEX = /* glsl */ `
  uniform highp sampler2D bones;
  uniform float counts[3];
  attribute float row;
  attribute float kind;
  attribute vec2 size;
  attribute vec2 lay;
  uniform vec3 across;
  uniform vec3 along;
  varying vec3 vTone, vNormal, vWorld;
  varying vec2 vUv, vAcross;
  varying float vKind;

  vec3 bone(int i, int line) { return texelFetch(bones, ivec2(i, line), 0).xyz; }

  void main() {
    int which = int(kind + 0.5);
    int n = int(counts[which] + 0.5);
    int line = int(row + 0.5) * 2;
    float s = position.x;
    int i = clamp(int(floor(s)), 0, n - 2);
    float f = s - float(i);
    vec3 p1 = bone(i, line), p2 = bone(i + 1, line);
    vec3 p0 = i > 0 ? bone(i - 1, line) : 2.0 * p1 - p2;
    vec3 p3 = i + 2 < n ? bone(i + 2, line) : 2.0 * p2 - p1;
    vec3 at, ahead;
    if (f <= 1.0) {
      vec3 a = p2 - p0, b = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3, c = 3.0 * p1 - p0 - 3.0 * p2 + p3;
      at = p1 + 0.5 * f * (a + f * (b + f * c));
      ahead = a + f * (2.0 * b + 3.0 * f * c);
    } else {
      // The frayed tuft runs on past the last point.
      at = p2 + (p2 - p1) * (f - 1.0);
      ahead = p2 - p1;
    }
    ahead = normalize(ahead + vec3(1e-6));
    // The strap's flat direction: from where it is bound round the neck, turning a little along its length.
    vec3 third = cross(along, across);
    float turn = lay.x + lay.y * s;
    vec3 flat_ = across * cos(turn) + third * sin(turn);
    vec3 side = flat_ - ahead * dot(flat_, ahead) + cross(ahead, third) * 0.15;
    // A strap that lies on something lies flat on it.
    vec3 rests = mix(bone(i, line + 1), bone(i + 1, line + 1), clamp(f, 0.0, 1.0));
    vec3 laid = cross(rests, ahead);
    side = normalize(side + laid * (dot(laid, side) < 0.0 ? -3.0 : 3.0) * length(side) + vec3(1e-6));
    vec3 up = cross(ahead, side);
    at += side * position.y * size.x + up * position.z * size.y;
    vTone = color;
    vNormal = side * normal.y + up * normal.z;
    vWorld = at;
    vUv = uv;
    vAcross = position.yz;
    vKind = kind;
    gl_Position = projectionMatrix * viewMatrix * vec4(at, 1.0);
  }
`;

export const STRAP_FRAGMENT = /* glsl */ `
  uniform sampler2D nap;
  varying vec3 vTone, vNormal, vWorld;
  varying vec2 vUv, vAcross;
  varying float vKind;
  ${LIGHT}
  void main() {
    vec3 n = normalize(vNormal);
    // A ribbon is seen from both sides.
    if (dot(n, cameraPosition - vWorld) < 0.0) n = -n;
    float grain = texture2D(nap, vec2(vUv.x * 14.0, vUv.y)).r;
    vec3 albedo = vTone * (0.7 + grain * 0.62);
    float sheen = 1.0;
    float edge = 0.0;
    if (vKind > 0.5) {
      // The braid: two families of cords passing over and under each other.
      float turn = atan(vAcross.y, vAcross.x) / 6.28318;
      float u = vUv.x * (vKind > 1.5 ? 260.0 : 150.0);
      float a = u + turn * 6.0, b = u - turn * 6.0;
      float over = mod(floor(a) + floor(b), 2.0);
      float cord = sin(fract(over > 0.5 ? a : b) * 3.14159);
      albedo *= (0.35 + 0.85 * sqrt(cord)) * (over > 0.5 ? 1.12 : 0.88);
    } else {
      // The cut edge shows the paler inside of the hide and catches the light.
      edge = smoothstep(0.62, 0.92, abs(vAcross.x));
      albedo = mix(albedo, albedo * 1.3 + vec3(0.035, 0.018, 0.01), edge);
      // Amber stitching along every fourth tail.
      if (vKind > 0.1 && abs(vAcross.x) < 0.2 && vUv.x > 0.012 && fract(vUv.x * 130.0) < 0.6) albedo = vec3(0.6, 0.33, 0.07);
      // Deep in the binding it is a little darker.
      albedo *= 0.75 + 0.25 * smoothstep(0.0, 0.1, vUv.x);
    }
    if (vKind < 0.5) albedo *= 0.62;
    vec3 tone = shade(albedo, n, vWorld, sheen, vKind > 0.5 ? 0.12 : 0.05);
    // A soft light along each edge tells one strap from the next.
    // What hangs faces away from both lamps: the room's own glow fills it.
    if (vKind < 0.5) tone += albedo * (0.06 + 0.75 * (1.0 - abs(n.y))) + edge * vec3(0.022, 0.01, 0.005);
    gl_FragColor = vec4(tone, 1.0);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }
`;

export const TURNED_VERTEX = /* glsl */ `
  attribute float gloss;
  varying vec3 vTone, vNormal, vWorld;
  varying vec2 vUv;
  varying float vGloss;
  void main() {
    vec4 at = modelMatrix * vec4(position, 1.0);
    vTone = color;
    vNormal = mat3(modelMatrix) * normal;
    vWorld = at.xyz;
    vUv = uv;
    vGloss = gloss;
    gl_Position = projectionMatrix * viewMatrix * at;
  }
`;

export const TURNED_FRAGMENT = /* glsl */ `
  uniform sampler2D grain;
  varying vec3 vTone, vNormal, vWorld;
  varying vec2 vUv;
  varying float vGloss;
  ${LIGHT}
  void main() {
    vec3 wood = texture2D(grain, vec2(vUv.x * 2.0, vUv.y)).rgb;
    vec3 albedo = vTone * mix(wood * 1.5, vec3(1.0), step(0.5, vGloss));
    gl_FragColor = vec4(shade(albedo, normalize(vNormal), vWorld, 0.5, vGloss > 0.5 ? 0.9 : 0.22), 1.0);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }
`;

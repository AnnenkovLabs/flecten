// The outside of each fruit, in its own space: GLSL chosen by the SKIN define.
export const SKIN_GLSL = /* glsl */ `
  /** Albedo of the skin at q; also how glossy it is, how much it shines of itself and a bent normal. */
  vec3 skin(vec3 q, inout vec3 n, out float gloss, out float sheen, out float fuzz) {
    float h = q.y / shape.y;
    float turn = atan(q.z, q.x + 1e-6) / 6.2831853;
    gloss = 50.0; sheen = 0.5; fuzz = 0.0;
  #if SKIN == 0
    // Jagged stripes: the noise is laid over the body itself, so it holds up at the poles.
    vec4 a = texture2D(noise, q.xy * 2.6 + q.z * 1.7);
    vec4 b = texture2D(noise, q.zy * 3.4 + q.x * 4.3);
    float s = sin(turn * 6.2831853 * 11.0 + (a.g - 0.5) * 9.0 + (b.r - 0.5) * 3.4);
    // Where the stripes would meet at the ends they break up into a mottle.
    float dark = mix(smoothstep(-0.25, 0.65, s), smoothstep(0.42, 0.62, b.g + (a.r - 0.5) * 0.5), smoothstep(0.55, 0.85, abs(h)));
    vec3 c = mix(mix(tone, tone * 1.5, b.g), tint * (0.8 + 0.5 * b.r), dark);
    c *= 0.85 + 0.3 * b.r;
    gloss = 70.0; sheen = 0.75;
  #elif SKIN == 1
    float u = turn * 9.0, v = h * 4.2;
    vec2 f = abs(fract(vec2(u + v, u - v)) - 0.5);
    float cell = max(f.x, f.y);
    vec4 a = texture2D(noise, vec2(turn * 6.0, h * 1.5));
    vec3 c = mix(tone * (0.85 + 0.4 * a.r), tint, smoothstep(0.34, 0.47, cell));
    c = mix(c, linear(96.0, 58.0, 18.0), smoothstep(0.16, 0.05, cell));
    c = mix(c, linear(236.0, 196.0, 90.0), smoothstep(0.05, 0.02, abs(cell - 0.2)) * 0.6);
    c = mix(c, tint, smoothstep(0.1, -0.9, h) * 0.3);
    n = normalize(n + (vec3(a.r, a.g, texture2D(noise, vec2(turn * 9.0, h * 3.0)).r) - 0.5) * 0.55);
    gloss = 18.0; sheen = 0.25;
  #elif SKIN == 2
    vec4 a = texture2D(noise, vec2(turn * 14.0, h * 0.55));
    vec4 b = texture2D(noise, vec2(turn * 4.0, h * 1.7));
    vec3 c = mix(tint, tone, smoothstep(0.3, 0.75, a.r * 0.65 + b.g * 0.5));
    c = mix(c, linear(196.0, 158.0, 108.0), smoothstep(0.72, 0.9, a.r) * 0.8);
    // Three eyes near the top.
    for (int i = 0; i < 3; i++) {
      float ang = float(i) * 2.0944 + 0.5;
      vec3 eye = normalize(vec3(cos(ang) * 0.34, 0.9, sin(ang) * 0.34)) * vec3(shape.x, shape.y, shape.x);
      c = mix(linear(30.0, 16.0, 8.0), c, smoothstep(0.008, 0.012, distance(q, eye)));
    }
    n = normalize(n + (vec3(a.r, b.r, a.g) - 0.5) * 0.7);
    gloss = 8.0; sheen = 0.1; fuzz = 0.55;
  #elif SKIN == 3
    vec4 a = texture2D(noise, vec2(turn * 5.0, h * 1.1));
    vec4 b = texture2D(noise, vec2(turn * 2.0, h * 0.4));
    vec3 c = mix(tint, tone, smoothstep(0.15, 0.7, b.g));
    c *= 0.82 + 0.22 * smoothstep(0.05, 0.45, a.b);
    n = normalize(n + (vec3(a.b, a.r, 1.0 - a.b) - 0.5) * 0.42);
    // The navel where the stem sat.
    c = mix(c, c * 0.45, smoothstep(0.93, 0.995, -h));
    gloss = 34.0; sheen = 0.7;
  #elif SKIN == 4
    vec4 a = texture2D(noise, vec2(turn * 3.0, h * 0.7));
    vec4 b = texture2D(noise, vec2(turn * 18.0, h * 0.8));
    vec4 d = texture2D(noise, vec2(turn * 6.0, h * 2.2));
    // Mostly blush, paling softly towards the foot, with fine short streaks in it.
    float blush = clamp(0.7 + (a.g - 0.5) * 0.55 + 0.3 * h + (b.r - 0.5) * 0.25, 0.0, 1.0);
    vec3 c = mix(tint, tone, blush);
    c = mix(c, tone * 0.55, smoothstep(0.55, 0.8, b.r) * blush * 0.25);
    c = mix(c, linear(245.0, 226.0, 150.0), smoothstep(0.16, 0.1, d.b) * step(0.45, d.a) * 0.45);
    c = mix(c, linear(150.0, 130.0, 50.0), smoothstep(0.82, 0.97, abs(h)) * 0.6);
    gloss = 110.0; sheen = 0.95;
  #elif SKIN == 5
    vec4 a = texture2D(noise, vec2(turn * 8.0, h * 1.8));
    vec4 b = texture2D(noise, vec2(turn * 22.0, h * 2.5));
    vec3 c = mix(tint, tone, a.g) * (0.7 + 0.7 * b.r);
    n = normalize(n + (vec3(b.r, a.r, b.g) - 0.5) * 0.6);
    gloss = 10.0; sheen = 0.08; fuzz = 1.0;
  #elif SKIN == 6
    vec4 a = texture2D(noise, vec2(turn * 2.0, h * 0.5));
    vec4 b = texture2D(noise, vec2(turn * 16.0, h * 1.8));
    float blush = clamp(0.5 + (a.g - 0.5) * 0.6 + 0.3 * sin(turn * 6.2831853 + 1.0) + (b.r - 0.5) * 0.2, 0.0, 1.0);
    vec3 c = mix(tone, tint, blush) * (0.92 + 0.16 * b.r);
    c *= 1.0 - 0.35 * exp(-pow(sin((turn * 6.2831853 - 1.2) * 0.5) / 0.07, 2.0));
    gloss = 9.0; sheen = 0.12; fuzz = 0.8;
  #elif SKIN == 7
    float row = h * 6.0;
    vec2 cell = vec2(turn * 13.0 + 0.5 * mod(floor(row), 2.0), row);
    vec2 f = (fract(cell) - 0.5) * vec2(1.0, 1.15);
    float d = length(f);
    vec3 c = tone * (0.85 + 0.3 * texture2D(noise, vec2(turn * 4.0, h)).g);
    c *= 0.62 + 0.38 * smoothstep(0.12, 0.42, d);
    c = mix(tint, c, smoothstep(0.1, 0.17, d));
    n = normalize(n + vec3(f.x, f.y, -f.x) * smoothstep(0.45, 0.15, d) * 0.8);
    c = mix(c, linear(245.0, 170.0, 110.0), smoothstep(0.72, 0.98, h) * 0.5);
    gloss = 80.0; sheen = 0.85;
  #elif SKIN == 8
    vec4 a = texture2D(noise, vec2(turn * 3.0, h * 0.8));
    vec3 c = tone * (0.75 + 0.5 * a.g);
    c = mix(c, linear(255.0, 130.0, 190.0), smoothstep(0.62, 0.85, a.r) * 0.5);
    gloss = 45.0; sheen = 0.55;
  #elif SKIN == 9
    vec4 a = texture2D(noise, vec2(turn * 6.0, h * 1.2));
    vec4 b = texture2D(noise, vec2(turn * 2.0, h * 0.5));
    vec3 c = tone * (0.9 + 0.2 * b.g);
    float ridge = abs(fract(turn * 5.0) - 0.5);
    c *= 1.0 - 0.3 * smoothstep(0.44, 0.5, ridge);
    c = mix(c, tint, smoothstep(0.8, 0.95, abs(h)));
    c = mix(c, tint * 0.6, smoothstep(0.12, 0.05, a.b) * step(0.72, a.a));
    c += tint * glow * (0.4 + 0.4 * sin(time * 9.0 + h * 9.0)) * 0.6;
    c += vec3(1.0, 0.95, 0.85) * glow * smoothstep(0.62, 0.85, texture2D(noise, vec2(turn * 4.0, h * 1.5 + time * 0.3)).g) * 0.8;
    gloss = 40.0; sheen = 0.6;
  #else
    vec4 a = texture2D(noise, vec2(turn * 3.0, h * 0.8));
    vec4 b = texture2D(noise, vec2(turn * 10.0, h * 2.6));
    vec3 c = mix(tone * 0.6, tone * 1.15, a.g);
    c = mix(c, tint, smoothstep(0.55, 0.82, a.r * 0.5 + b.r * 0.55) * 0.55);
    n = normalize(n + (vec3(b.r, a.r, b.g) - 0.5) * 0.28);
    gloss = 45.0; sheen = 0.7;
  #endif
    return c;
  }
`;

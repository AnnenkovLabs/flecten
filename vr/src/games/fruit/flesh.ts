// The inside of each fruit where the blade went through, in its own space: GLSL chosen by the FLESH define.
export const FLESH_GLSL = /* glsl */ `
  /** A seed pointing away from the middle: x outwards, y along the ring, in metres; 0 inside. */
  float drop(vec2 d, vec2 size) {
    d.y /= 1.0 - 0.45 * clamp(-d.x / size.x, -0.6, 1.0);
    return length(d / size) - 1.0;
  }
  /** Where p falls in a ring of n cells at radius ring: offset from that cell's middle, and its number. */
  vec3 around(float rn, float phi, float n, float ring, float twist, float wild) {
    float a = phi / 6.2831853 * n + twist;
    float k = mod(floor(a), n);
    float luck = fract(k * 0.618 + ring * 7.3);
    float off = (luck - 0.5) * wild;
    return vec3((rn - ring - off) * shape.x, (fract(a) - 0.5) * 6.2831853 / n * rn * shape.x, fract(luck * 13.1));
  }

  /** Albedo of the cut face at q on the plane (n, w), and how wet it is. px is a pixel in metres. */
  vec3 flesh(vec3 q, vec3 n, float w, float px, out float wet) {
    float h = q.y / shape.y;
    float ax = q.x - shape2.x * (h * h - 0.35);
    float rr = length(vec2(ax, q.z)) / (shape.x * max(1.0 + shape.w * h, 0.3));
    float rn = sqrt(pow(max(rr, 1e-4), 2.0 / shape.z) + h * h);
    vec3 mid = vec3(shape2.x * (h * h - 0.35), shape2.x == 0.0 ? 0.0 : q.y, 0.0);
    vec3 c0 = mid - n * (dot(n, mid) - w);
    vec3 e1 = normalize(cross(n, abs(n.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
    vec3 e2 = cross(n, e1);
    vec2 p = vec2(dot(q - c0, e1), dot(q - c0, e2));
    float phi = atan(p.y, p.x + 1e-6);
    vec4 big = texture2D(noise, p * 4.5 + 0.3);
    vec4 fine = texture2D(noise, p * 17.0);
    float rays = texture2D(noise, vec2(phi / 6.2831853 * 3.0, rn * 0.35)).r;
    wet = 1.0;
    vec3 c;
  #if FLESH == 0
    // Deep clean red, darker towards the heart.
    c = mix(linear(150.0, 0.0, 12.0), linear(236.0, 10.0, 22.0), smoothstep(0.05, 0.68, rn + (big.g - 0.5) * 0.16));
    c *= 1.0 - 0.16 * smoothstep(0.55, 0.8, rays) * smoothstep(0.75, 0.45, rn) * smoothstep(0.08, 0.3, rn);
    float edge = rn + (big.r - 0.5) * 0.02;
    c = mix(c, linear(255.0, 118.0, 108.0), smoothstep(0.77, 0.83, edge));
    c = mix(c, linear(232.0, 244.0, 200.0), smoothstep(0.83, 0.87, edge));
    c = mix(c, linear(150.0, 204.0, 90.0), smoothstep(0.9, 0.955, edge));
    float skinny = smoothstep(0.958, 0.968, rn);
    c = mix(c, mix(tint, tone, step(0.6, texture2D(noise, vec2(phi * 1.7, 0.2)).r)), skinny);
    wet *= 1.0 - 0.7 * smoothstep(0.8, 0.9, rn);
    for (int i = 0; i < 2; i++) {
      vec3 s = around(rn, phi, i == 0 ? 15.0 : 8.0, i == 0 ? 0.6 : 0.4, i == 0 ? 0.0 : 0.4, i == 0 ? 0.14 : 0.12);
      float d = drop(s.xy, i == 0 ? vec2(0.0115, 0.0068) : vec2(0.0092, 0.0056));
      float aa = max(0.06, px / 0.006);
      c = mix(c, linear(108.0, 0.0, 10.0), smoothstep(0.55, 0.0, d) * 0.5 * step(0.1, s.z));
      vec3 seed = mix(linear(12.0, 4.0, 3.0), linear(70.0, 22.0, 8.0), step(0.85, s.z));
      seed += 0.16 * smoothstep(0.6, 0.0, length(s.xy / 0.0045 - vec2(-0.3, 0.7)));
      c = mix(c, seed, smoothstep(aa, -aa, d) * step(0.1, s.z));
    }
  #elif FLESH == 1
    float fibre = texture2D(noise, vec2(phi / 6.2831853 * 8.0, rn * 0.7)).r;
    c = mix(linear(246.0, 170.0, 0.0), linear(255.0, 226.0, 70.0), smoothstep(0.35, 0.72, fibre) * 0.9 + 0.1 * big.g);
    c = mix(c, linear(255.0, 246.0, 170.0), smoothstep(0.62, 0.8, rays) * smoothstep(0.85, 0.4, rn) * 0.7);
    c = mix(c, linear(228.0, 146.0, 0.0), smoothstep(0.6, 0.3, fine.b) * 0.3);
    c = mix(c, linear(255.0, 238.0, 164.0), smoothstep(0.23, 0.18, rn + (fine.r - 0.5) * 0.06));
    c = mix(c, linear(214.0, 150.0, 10.0), smoothstep(0.02, 0.0, abs(rn - 0.21)) * 0.7);
    vec3 s = around(rn, phi, 15.0, 0.78, 0.0, 0.06);
    c = mix(c, linear(190.0, 120.0, 10.0), smoothstep(0.3, -0.2, drop(s.xy, vec2(0.007, 0.004))));
    float jag = rn + (rays - 0.5) * 0.06;
    c = mix(c, linear(170.0, 116.0, 16.0), smoothstep(0.88, 0.91, jag));
    c = mix(c, linear(84.0, 66.0, 22.0), smoothstep(0.94, 0.96, jag));
  #elif FLESH == 2
    c = linear(250.0, 250.0, 242.0) * (0.92 + 0.12 * big.g);
    c = mix(c, linear(222.0, 224.0, 214.0), smoothstep(0.6, 0.9, rays) * 0.5);
    c = mix(c, linear(120.0, 78.0, 46.0), smoothstep(0.835, 0.855, rn));
    c = mix(c, linear(70.0, 42.0, 22.0), smoothstep(0.885, 0.9, rn));
    c = mix(c, tone * (0.7 + 0.8 * fine.r), smoothstep(0.93, 0.95, rn));
    wet *= 0.6 * (1.0 - smoothstep(0.85, 0.9, rn));
  #elif FLESH == 3
    float wedges = 10.0;
    float a = phi / 6.2831853 * wedges + 0.3 + (big.r - 0.5) * 0.12;
    float k = mod(floor(a), wedges);
    float side = min(fract(a), 1.0 - fract(a)) * 6.2831853 / wedges * rn * shape.x;
    vec4 pulp = texture2D(noise, vec2(rn * shape.x * 16.0 + k * 0.31, fract(a) * 0.55 + k * 0.17));
    c = juiceTone;
    c *= 0.5 + 0.7 * smoothstep(0.75, 0.15, pulp.b);
    c = mix(c, vec3(1.0, 0.9, 0.55), smoothstep(0.66, 0.9, pulp.a) * smoothstep(0.55, 0.2, pulp.b) * 0.5);
    vec3 pith = linear(255.0, 240.0, 204.0);
    float rim = 0.845 - 0.05 * smoothstep(0.006, 0.0, side);
    c = mix(c, pith, smoothstep(0.0013, 0.0007, side));
    c = mix(c, pith, smoothstep(rim - 0.012, rim + 0.012, rn));
    c = mix(c, pith, smoothstep(0.15, 0.1, rn));
    float peel = smoothstep(0.925, 0.945, rn);
    c = mix(c, tone * (0.85 + 0.4 * fine.a), peel);
    wet *= 1.0 - smoothstep(rim - 0.02, rim, rn) * 0.8;
  #elif FLESH == 4
    // White and juicy: brighter than the light on it, with a breath of green under the skin.
    c = mix(linear(255.0, 255.0, 246.0), linear(250.0, 252.0, 226.0), smoothstep(0.3, 0.8, big.g)) * 1.28;
    c = mix(c, linear(226.0, 248.0, 168.0), smoothstep(0.84, 0.95, rn) * 0.75);
    float star = 0.25 + 0.075 * cos(phi * 5.0);
    c = mix(c, linear(246.0, 232.0, 160.0), smoothstep(star + 0.02, star - 0.02, rn) * 0.8);
    c = mix(c, linear(176.0, 190.0, 96.0), smoothstep(0.018, 0.0, abs(rn - star)) * 0.6);
    vec3 s = around(rn, phi, 5.0, 0.15, 0.5, 0.0);
    float d = drop(s.xy, vec2(0.0068, 0.0036));
    c = mix(c, linear(170.0, 140.0, 66.0), smoothstep(0.7, 0.1, d));
    c = mix(c, linear(66.0, 28.0, 8.0), smoothstep(0.1, -0.15, d));
    c = mix(c, tone, smoothstep(0.952, 0.965, rn));
    wet *= 0.55;
  #elif FLESH == 5
    c = mix(linear(196.0, 234.0, 72.0), linear(92.0, 170.0, 14.0), smoothstep(0.3, 0.8, rn));
    float ray = smoothstep(0.48, 0.75, texture2D(noise, vec2(phi / 6.2831853 * 11.0, rn * 0.2)).r);
    c = mix(c, linear(236.0, 248.0, 170.0), ray * smoothstep(0.82, 0.3, rn) * 0.85);
    c = mix(c, linear(246.0, 248.0, 212.0), smoothstep(0.29, 0.22, rn + (fine.r - 0.5) * 0.08));
    for (int i = 0; i < 2; i++) {
      vec3 s = around(rn, phi, i == 0 ? 26.0 : 17.0, i == 0 ? 0.47 : 0.36, i == 0 ? 0.0 : 0.5, 0.08);
      c = mix(c, linear(14.0, 12.0, 4.0), smoothstep(0.25, -0.2, drop(s.xy, vec2(0.0029, 0.00165))) * step(0.12, s.z));
    }
    c = mix(c, linear(150.0, 184.0, 40.0), smoothstep(0.9, 0.93, rn));
    c = mix(c, tone, smoothstep(0.945, 0.962, rn));
  #elif FLESH == 6
    c = mix(linear(255.0, 188.0, 40.0), linear(255.0, 148.0, 22.0), smoothstep(0.3, 0.8, big.g));
    c = mix(c, linear(255.0, 220.0, 100.0), smoothstep(0.62, 0.85, rays) * 0.6);
    c = mix(c, linear(208.0, 24.0, 36.0), smoothstep(0.62, 0.36, rn + (rays - 0.5) * 0.3));
    float pit = sqrt(rr * rr * 1.5 + h * h * 0.62) + (fine.r - 0.5) * 0.02;
    vec4 wrinkle = texture2D(noise, vec2(p.x * 40.0, p.y * 14.0));
    c = mix(c, linear(130.0, 14.0, 22.0), smoothstep(0.43, 0.36, pit));
    c = mix(c, mix(linear(86.0, 34.0, 14.0), linear(190.0, 100.0, 48.0), wrinkle.r), smoothstep(0.34, 0.31, pit));
    c = mix(c, tint, smoothstep(0.945, 0.965, rn));
    wet *= 1.0 - 0.5 * smoothstep(0.34, 0.3, pit);
  #elif FLESH == 7
    c = mix(linear(255.0, 186.0, 180.0), linear(236.0, 24.0, 46.0), smoothstep(0.3, 0.82, rn + (fine.r - 0.5) * 0.14));
    float vein = smoothstep(0.55, 0.78, texture2D(noise, vec2(phi / 6.2831853 * 5.0, rn * 0.12)).r);
    c = mix(c, linear(255.0, 226.0, 220.0), vein * smoothstep(0.85, 0.35, rn));
    c = mix(c, linear(255.0, 236.0, 224.0), smoothstep(0.34, 0.22, rn + (fine.g - 0.5) * 0.3));
    c = mix(c, tone * 0.85, smoothstep(0.93, 0.96, rn));
  #elif FLESH == 8
    c = linear(244.0, 236.0, 242.0) * (0.82 + 0.26 * big.g);
    c = mix(c, linear(205.0, 196.0, 214.0), smoothstep(0.55, 0.25, fine.b) * 0.5);
    vec4 specks = texture2D(noise, p * 12.0 + 0.17);
    c = mix(c, linear(16.0, 10.0, 14.0), smoothstep(0.3, 0.18, specks.b) * step(0.25, specks.a) * step(rn, 0.79));
    c = mix(c, linear(255.0, 128.0, 186.0), smoothstep(0.78, 0.85, rn));
    c = mix(c, tone, smoothstep(0.855, 0.875, rn));
  #elif FLESH == 9
    c = mix(linear(255.0, 236.0, 164.0), linear(255.0, 248.0, 204.0), smoothstep(0.3, 0.75, big.g + (fine.r - 0.5) * 0.4));
    float third = abs(fract(phi / 6.2831853 * 3.0) - 0.5);
    c = mix(c, linear(236.0, 196.0, 110.0), smoothstep(0.035, 0.0, third * rn) * step(rn, 0.6));
    vec3 s = around(rn, phi, 12.0, 0.22, 0.0, 0.14);
    c = mix(c, linear(104.0, 66.0, 20.0), smoothstep(0.3, -0.2, drop(s.xy, vec2(0.0017, 0.0013))) * step(0.3, s.z));
    c = mix(c, linear(255.0, 244.0, 196.0), smoothstep(0.78, 0.8, rn));
    c = mix(c, tone, smoothstep(0.885, 0.905, rn));
    c = mix(c, c * 0.45 + tone * 0.8, glow);
    wet *= 0.5;
  #else
    c = linear(176.0, 0.0, 32.0);
  #endif
    return c;
  }
`;

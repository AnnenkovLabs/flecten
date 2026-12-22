// 2D outlines of the eight mascots, roughly inside [-0.92, 0.92]. Distances are approximate and negative inside.
float smin(float a, float b, float k) {
  float h = max(k - abs(a - b), 0.0) / k;
  return min(a, b) - h * h * k * 0.25;
}
float sdBox(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + r;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
float sdHexagon(vec2 p, float r) {
  const vec3 k = vec3(-0.866025404, 0.5, 0.577350269);
  p = abs(p);
  p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
  p -= vec2(clamp(p.x, -k.z * r, k.z * r), r);
  return length(p) * sign(p.y);
}
float sdTeardrop(vec2 p, float r1, float r2, float h) {
  p.x = abs(p.x);
  float b = (r1 - r2) / h, a = sqrt(1.0 - b * b), k = dot(p, vec2(-b, a));
  if (k < 0.0) return length(p) - r1;
  if (k > a * h) return length(p - vec2(0.0, h)) - r2;
  return dot(p, vec2(a, b)) - r1;
}
float sdStar5(vec2 p, float r, float rf) {
  const vec2 k1 = vec2(0.809016994375, -0.587785252292);
  const vec2 k2 = vec2(-k1.x, k1.y);
  p.x = abs(p.x);
  p -= 2.0 * max(dot(k1, p), 0.0) * k1;
  p -= 2.0 * max(dot(k2, p), 0.0) * k2;
  p.x = abs(p.x);
  p.y -= r;
  vec2 ba = rf * vec2(-k1.y, k1.x) - vec2(0.0, 1.0);
  float h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
  return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

// Cores: the visible outline is the core grown by the body's rounding radius, so every body is smooth and plump.
// Cores: the visible outline is the core grown by the body's rounding radius, so every body is smooth and plump.
float shape2(int id, vec2 p) {
  if (id == 0) return length(p) - 0.04;                                      // ball
  if (id == 1) return smin(sdBox(p, vec2(0.34, 0.36), 0.0), length(p) - 0.3, 0.16); // cushion, sides slightly swollen
  if (id == 2) return sdHexagon(p.yx, 0.44);                                  // nut
  if (id == 3) {                                                             // clover: four broad lobes
    float d = length(p) - 0.2;
    for (int i = 0; i < 4; i++) {
      float a = 1.5707963 * float(i);
      d = smin(d, length(p - 0.5 * vec2(cos(a), sin(a))) - 0.1, 0.2);
    }
    return d;
  }
  if (id == 4) return sdTeardrop(p + vec2(0.0, 0.3), 0.3, 0.0, 0.76);      // drop
  if (id == 5) return (length(p) - (0.44 + 0.105 * cos(5.0 * atan(p.x, p.y)))) * 0.9; // flower: five shallow petals
  if (id == 6) return sdStar5(p + vec2(0.0, 0.1), 0.78, 0.4);               // star
  p.y -= 0.17 * (1.0 - abs(cos(p.x * 5.6))) * smoothstep(0.0, -0.4, p.y);   // ghost: scalloped hem
  return sdBox(p + vec2(0.0, 0.04), vec2(0.5, 0.64), p.y > 0.1 ? 0.46 : 0.08);
}

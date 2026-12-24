/**
 * The plush behind in rest space: each half squashed along the blow and spread sideways, the far side lagging
 * most, the underside hanging heavier, a dent where it landed, a ripple running out through the wool, the halves
 * bulging where they press together. One form, blended across the crease: never a scaled ball.
 */
export const CUSHIONS = /* glsl */ `
  attribute vec4 seat;    // left to right half, how much behind, how far out, how much tail
  uniform vec4 seatAt;    // half gap, height, depth, half width
  uniform vec3 push[2];
  uniform vec3 blow[2];
  uniform vec4 struck[2]; // where the last blow landed, seconds since
  uniform vec2 force;
  uniform vec3 wag;
  float ripple_;

  vec3 sprung(int k, float flip, vec3 p, inout vec3 n) {
    vec3 c = vec3(seatAt.x * flip, seatAt.y, seatAt.z);
    vec3 a = blow[k];
    float squash = clamp(dot(push[k], a) / seatAt.w, -0.4, 0.45);
    vec3 q = p - c;
    float along = dot(q, a);
    vec3 across = q - a * along;
    float belly = exp(-2.0 * along * along / (seatAt.w * seatAt.w));
    float spread = 1.0 + squash * 0.45 * belly;
    float press = 1.0 - squash * 0.6;
    float lag = 0.45 + 0.7 * seat.z;
    float heavy = 1.0 + 0.3 * clamp(-q.y / seatAt.w, -1.0, 1.0);
    float na = dot(n, a);
    n = a * na / press + (n - a * na) / spread;
    return c + a * along * press + across * spread + push[k] * lag * heavy;
  }

  void cushions(inout vec3 p, inout vec3 n) {
    vec3 rest = p;
    if (seat.y > 0.0) {
      vec3 ln = n, rn = n;
      vec3 left = sprung(1, -1.0, p, ln);
      vec3 right = sprung(0, 1.0, p, rn);
      p = mix(p, mix(left, right, seat.x), seat.y);
      n = normalize(mix(n, mix(ln, rn, seat.x), seat.y));
      // Driven towards each other, they bulge out beside the crease.
      p.z -= max(0.0, push[1].x - push[0].x) * 0.6 * exp(-rest.x * rest.x * 30.0) * seat.y;
    }
    p += wag * seat.w;
    ripple_ = 0.0;
    for (int k = 0; k < 2; k++) {
      float age = struck[k].w;
      if (age > 1.2) continue;
      float power = k == 0 ? force.x : force.y;
      float d = distance(rest, struck[k].xyz);
      // The dent stays a moment, as stuffing does.
      p += blow[k] * power * 0.11 * exp(-age * 7.0) * exp(-d * d * 36.0);
      float front = age * 1.8;
      float wave = power * exp(-age * 3.8) * exp(-d * 1.5) * sin((d - front) * 21.0) * (1.0 - smoothstep(front - 0.04, front + 0.1, d));
      p += n * wave * 0.042;
      ripple_ += wave;
    }
  }
`;

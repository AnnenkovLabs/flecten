/**
 * The face, drawn on the body itself in its rest space, so it deforms with the plush and costs no draw call:
 * ink eyes with lids, thread brows and a stitched mouth.
 */
export const FACE = /* glsl */ `
  uniform vec3 face;   // eye height, half gap, mouth height
  uniform vec2 look;
  uniform vec2 lids;   // upper, lower
  uniform vec2 brows;  // raise, worry
  uniform vec4 mouth;  // open, smile, round, shift
  uniform float blush;

  float cover(float d) { return 1.0 - smoothstep(-fwidth(d), fwidth(d), d); }

  /** Paints the features over the fur colour and returns how close any of them is, to part the pile. */
  float drawFace(vec3 p, vec3 thread, inout vec3 col, inout float painted) {
    if (p.z < 0.05) return 1.0;
    float side = p.x - look.x * 0.055 > 0.0 ? 1.0 : -1.0;
    vec2 size = vec2(0.079, 0.122);
    vec2 q = p.xy - vec2(side * face.y + look.x * 0.055, face.x + look.y * 0.045);
    float oval = (length(q / size) - 1.0) * size.x;
    float across = q.x / size.x;
    // Lids slide over the eye from above and, when it smiles, from below.
    float upper = size.y * (1.08 - 2.16 * lids.x) - across * across * 0.018;
    float lower = -size.y * (1.08 - 1.5 * lids.y) + (1.0 - min(1.0, across * across)) * size.y * 0.6 * lids.y;
    float open = max(oval, max(q.y - upper, lower - q.y));
    float shut = smoothstep(0.62, 0.86, lids.x + lids.y * 0.45);
    float curve = (lids.y > 0.3 ? -1.0 : 1.0) * (across * across - 0.5) * 0.04;
    float line = max(abs(q.y - curve + 0.012) - 0.013, abs(q.x) - size.x * 1.08);
    float eye = mix(open, line, shut);
    // The eye sits in a soft dimple.
    col *= 1.0 - 0.22 * (1.0 - smoothstep(0.0, 0.055, max(oval, 0.0))) * (1.0 - cover(eye));
    vec3 ink = mix(vec3(0.0032, 0.0026, 0.012), vec3(0.016, 0.012, 0.045), smoothstep(0.02, -0.11, q.y));
    float glint = max(cover(length((q - vec2(-0.022, 0.043)) * vec2(1.0, 0.9)) - 0.025), cover(length(q - vec2(0.024, -0.045)) - 0.01) * 0.55);
    ink = mix(ink, vec3(0.86, 0.85, 0.95), glint * (1.0 - shut));
    float ea = cover(eye);
    col = mix(col, ink, ea);
    painted = max(painted, ea);

    float brow = 1.0;
    #ifndef CAT
    vec2 b = p.xy - vec2(side * face.y * 1.02 + look.x * 0.03, face.x + size.y + 0.062 + brows.x * 0.05);
    float arch = -b.x * b.x * 3.2 - brows.y * side * b.x * 0.62;
    brow = length(vec2(max(abs(b.x) - 0.052, 0.0), b.y - arch)) - 0.0105;
    float ba = cover(brow);
    col = mix(col, thread * (0.85 + 0.3 * step(0.3, fract(b.x * 42.0))), ba * 0.9);
    painted = max(painted, ba);
    #endif

    vec2 m = p.xy - vec2(mouth.w, face.z);
    float wide = 0.098 + mouth.y * 0.014;
    float k = clamp(m.x / wide, -1.0, 1.0);
    float lip = mouth.y * 0.048 * (k * k - 0.55);
    float closed = length(vec2(max(abs(m.x) - wide, 0.0), m.y - lip)) - 0.0105;
    float top = lip + 0.008;
    float bottom = lip - mouth.x * 0.13 * sqrt(1.0 - k * k) - 0.008;
    float gape = max(max(m.y - top, bottom - m.y), abs(m.x) - wide);
    float ring = length(m * vec2(1.18, 1.0)) - (0.024 + mouth.x * 0.038);
    float talking = smoothstep(0.03, 0.12, mouth.x);
    float shape = mix(mix(closed, gape, talking), ring, mouth.z);
    float ma = cover(shape);
    float tongue = cover(length((m - vec2(0.0, mix(bottom, -0.04, mouth.z))) * vec2(0.75, 1.3)) - 0.045) * max(talking, mouth.z);
    float stitch = mix(0.72 + 0.28 * step(0.24, fract(m.x * 34.0 + 0.12)), 1.0, max(talking, mouth.z));
    vec3 inside = mix(thread * 0.55, vec3(0.055, 0.008, 0.035), max(talking, mouth.z));
    col = mix(col, mix(inside, vec3(0.6, 0.11, 0.1), tongue), ma * stitch);
    // A lighter seam where the lips are sewn in.
    col *= 1.0 - 0.16 * (1.0 - smoothstep(0.0, 0.028, max(shape, 0.0))) * (1.0 - ma);
    painted = max(painted, ma * stitch);

    // Warmth in the cheeks when it smiles.
    vec2 c = vec2(abs(p.x - look.x * 0.03) - face.y - 0.13, p.y - face.z - 0.07);
    col = mix(col, vec3(0.93, 0.22, 0.16), exp(-dot(c, c) * 190.0) * 0.26 * max(0.0, mouth.y));
    col = mix(col, vec3(0.9, 0.12, 0.14), exp(-dot(c, c) * 110.0) * 0.6 * blush);
    return min(min(eye, brow), shape);
  }
`;

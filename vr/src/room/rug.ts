/** The braided rug, drawn where it lies: bands of muted plum and cream, each braid plaited and rounded. */
import { Color, Vector2 } from "three";
import { RUG } from "./layout";

/** Metres across one braid. */
const BRAID = 0.065;

export function rugUniforms(): { rugAt: { value: Vector2 }; dyes: { value: Color[] } } {
  return {
    rugAt: { value: new Vector2(RUG.x, RUG.z) },
    dyes: {
      value: [new Color(0x76657c), new Color(0xc4b198), new Color(0x8a7287), new Color(0xa17763)],
    },
  };
}

export const RUG_PATTERN = /* glsl */ `
  uniform vec2 rugAt;
  uniform vec3 dyes[4];

  vec3 dye(float braid) {
    // Three braids of plum, one of cream, two of mauve, one of clay, one of cream.
    float k = mod(floor(braid / 2.0), 8.0);
    if (k < 3.0) return dyes[0];
    if (k < 4.0) return dyes[1];
    if (k < 6.0) return dyes[2];
    return k < 7.0 ? dyes[3] : dyes[1];
  }

  // The colour here; height is how far the braid stands up, 0 to 1.
  vec3 rugTone(out float height) {
    vec2 d = vWorld.xz - rugAt;
    float angle = atan(d.y, d.x);
    float r = length(d) / (1.0 + 0.012 * sin(angle * 3.0 + 1.0) + 0.006 * sin(angle * 7.0));
    float k = r / ${BRAID.toFixed(3)};
    float i = floor(k);
    float f = fract(k);
    float pixel = length(fwidth(d));
    vec3 col = mix(dye(i - 1.0), dye(i), smoothstep(0.0, pixel / ${BRAID.toFixed(3)} * 1.5, f));
    // Rounded across, plaited along: slanted strands that fade out before they could shimmer.
    float round_ = sin(f * 3.14159);
    float strands = floor(6.28318 * (i + 0.5) * ${BRAID.toFixed(3)} / 0.034);
    float s = angle / 6.28318 * strands + abs(f - 0.5) * 1.3;
    float plait = smoothstep(0.2, 0.5, abs(fract(s) - 0.5)) * (1.0 - smoothstep(0.006, 0.014, pixel));
    height = sqrt(max(round_, 0.0)) * (1.0 - 0.35 * plait);
    return col * (0.74 + 0.32 * sqrt(max(round_, 0.0))) * (1.0 - 0.16 * plait);
  }
`;

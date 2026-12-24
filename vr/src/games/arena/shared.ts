// The light state every part of the night reads, and the few colours they agree on.
import { Color, Vector2, Vector4 } from "three";
import { ARCHES } from "./layout";

/** The two hands' tones and the one accent of the drop. */
export const IRIS = new Color(0.24, 0.1, 1);
export const AMBER = new Color(1, 0.33, 0.025);
export const ACCENT = new Color(0.03, 1, 0.62);

/** The saturated light of a felt colour: what a cube, a blade or a spark of that colour glows with. */
export function vivid(tone: Color, out: Color): Color {
  out.setRGB(tone.r ** 1.5, tone.g ** 1.5, tone.b ** 1.5);
  return out.multiplyScalar(1 / Math.max(out.r, out.g, out.b, 0.001));
}

export function createShared() {
  return {
    time: { value: 0 },
    /** Song position in beats. */
    beat: { value: 0 },
    /** 1 lit; near 0 on the black beat before a drop. */
    light: { value: 1 },
    /** Lamp levels of the arches from near to far, and how far each is turned about the track. */
    arch: { value: new Array<number>(ARCHES.count).fill(0) },
    turn: { value: new Array<number>(ARCHES.count).fill(0) },
    tone: { value: new Color().copy(IRIS) },
    /** The lines in the ice: what they hold, and the age and power of the last kick's pulse. */
    deck: { value: 0 },
    pulse: { value: new Vector2(9, 0) },
    /** The beams left and right, their sweep, and how far a build has narrowed them. */
    sides: { value: new Vector2() },
    sweep: { value: 0 },
    narrow: { value: 0 },
    /** The northern light: how much of the sky it fills, and its colour. */
    sky: { value: 0 },
    high: { value: new Color().copy(IRIS) },
    /** What the lamps cast on snow and ice, left and right. */
    wash: { value: [new Color(), new Color()] as [Color, Color] },
    /** x, z, age and strength of the last hit of each hand. */
    hits: { value: [new Vector4(0, 0, 9, 0), new Vector4(0, 0, 9, 0)] },
  };
}
export type Shared = ReturnType<typeof createShared>;

const vec3 = (c: Color): string => `vec3(${c.r}, ${c.g}, ${c.b})`;

export const GLSL = /* glsl */ `
  const vec3 HAZE = vec3(0.0022, 0.0042, 0.012);
  const vec3 IRIS = ${vec3(IRIS)};
  const vec3 AMBER = ${vec3(AMBER)};
  vec3 misted(vec3 c, float d) {
    return mix(c, HAZE, 1.0 - exp(-max(d - 6.0, 0.0) * 0.014));
  }
  // A line of even width that fades instead of shimmering once it is thinner than a pixel.
  float line(float d, float width, float soft) {
    return (1.0 - smoothstep(width, width + soft * 1.5, d)) * min(1.0, width * 1.6 / soft);
  }
`;

/** The light lines in the ice at p (x, z): held faintly, and every kick runs down them to the horizon. */
export const DECK_GLSL = /* glsl */ `
  uniform float deck;
  uniform vec2 pulse;
  uniform vec3 tone;
  vec3 lanes(vec2 p) {
    float side = abs(p.x);
    float away = max(0.0, -p.y);
    float soft = max(fwidth(side), 0.001);
    // Wider far off, or the pulse would vanish before the horizon.
    float wide = 0.006 + away * 0.0007;
    float thin = line(abs(side - 0.43), wide, soft) + line(abs(side - 1.25), wide * 1.6, soft);
    float spread = exp(-abs(side - 1.25) * 14.0) * 0.14 + exp(-abs(side - 0.43) * 18.0) * 0.1;
    float head = 75.0 * pow(clamp(pulse.x / 0.4, 0.0, 1.0), 1.6);
    float front = (away - head) / (0.7 + head * 0.1);
    float tail = away < head ? exp((away - head) * 0.25) * 0.4 : 0.0;
    float run = (exp(-front * front) + tail) * pulse.y * (1.0 - smoothstep(0.4, 0.55, pulse.x));
    return (tone * (deck * 0.35 + run * 1.7) + vec3(run * run * 0.5)) * (thin + spread * (0.4 + run));
  }
`;

/** The ring a hit leaves on flat ground at p (x, z), in the colour of the hand. */
export const GLOW_GLSL = /* glsl */ `
  uniform vec4 hits[2];
  vec3 struck(vec2 p) {
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 2; i++) {
      vec4 h = hits[i];
      vec2 q = p - h.xy;
      float ring = length(q) - 0.1 - 0.55 * (1.0 - exp(-h.z * 9.0));
      float light = exp(-dot(q, q) * 9.0) * exp(-h.z * 11.0) * 0.5 + exp(-ring * ring * 900.0) * exp(-h.z * 13.0) * 1.8;
      sum += (i == 0 ? IRIS : AMBER) * light * h.w;
    }
    return sum;
  }
`;

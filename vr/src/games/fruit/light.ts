// The one light of the veranda: two paper lanterns, the night above, and what changes them.
import { Color, Vector3 } from "three";

/** Shared by the wall, the stains, the fruit and the juice; the round moves them. */
export const LIGHT = {
  /** The two lanterns in world space. */
  lampA: { value: new Vector3(-1.9, 2.3, -2) },
  lampB: { value: new Vector3(1.9, 2.3, -2) },
  /** Their colour and strength; warmer and stronger as the person heats up. */
  lamp: { value: new Color(1, 0.62, 0.28) },
  /** 0 to 1, frost creeping in while time is frozen. */
  frost: { value: 0 },
  /** 0 to 1 while everything counts double. */
  gold: { value: 0 },
  time: { value: 0 },
};

export const LIGHT_GLSL = /* glsl */ `
  uniform vec3 lampA, lampB, lamp;
  uniform float frost, gold, time;
  /** Warm light reaching a surface at p with normal n. */
  vec3 lanterns(vec3 p, vec3 n) {
    vec3 a = lampA - p, b = lampB - p;
    float da = dot(a, a), db = dot(b, b);
    float la = max(dot(n, a) * inversesqrt(da) * 0.7 + 0.3, 0.0) / (1.0 + 0.55 * da);
    float lb = max(dot(n, b) * inversesqrt(db) * 0.7 + 0.3, 0.0) / (1.0 + 0.55 * db);
    return lamp * (la + lb) * 2.3;
  }
  vec3 linear(float r, float g, float b) {
    return pow(vec3(r, g, b) / 255.0, vec3(2.2));
  }
`;

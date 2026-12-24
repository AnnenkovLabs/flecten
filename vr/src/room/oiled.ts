/**
 * The sheen of an oiled table: the window, the fire and the lantern mirrored as soft shapes that move with the
 * head. The three are flat rectangles and a ball met by the mirrored ray, sharper the nearer they are, so no
 * reflection map is stored or sampled.
 */
import { Vector3 } from "three";
import { FIRE, FIREPLACE, LAMP, onFarWall, onHearth, WINDOW } from "./layout";

export function oiledUniforms(): Record<string, { value: Vector3 }> {
  const [ax, az] = onFarWall(WINDOW.u0);
  const [bx, bz] = onFarWall(WINDOW.u1);
  const across = new Vector3(bx - ax, 0, bz - az).normalize();
  const inward = new Vector3(-across.z, 0, across.x);
  const glazing = new Vector3((ax + bx) / 2, (WINDOW.y0 + WINDOW.y1) / 2, (az + bz) / 2);
  const hearth = new Vector3(
    ...onHearth(0, (FIREPLACE.floor + FIREPLACE.lintel) / 2, FIREPLACE.depth),
  );
  return {
    wallAcross: { value: across },
    wallInward: { value: inward },
    glazing: { value: glazing },
    hearth: { value: hearth },
    flames: { value: new Vector3(FIRE.x, FIRE.y, FIRE.z) },
    lantern: { value: new Vector3(LAMP.x, LAMP.y, LAMP.z) },
  };
}

export const OILED = /* glsl */ `
  uniform vec3 wallAcross, wallInward, glazing, hearth, flames, lantern;

  /** How much of a rectangle on the far wall the ray sees; x and y are the hit, from its middle. */
  float pane(vec3 ray, vec3 centre, vec2 size, out vec2 hit) {
    hit = vec2(9.0);
    float facing = dot(ray, wallInward);
    if (facing > -0.05) return 0.0;
    float t = dot(centre - vWorld, wallInward) / facing;
    if (t <= 0.0) return 0.0;
    vec3 d = vWorld + ray * t - centre;
    hit = vec2(dot(d, wallAcross), d.y);
    float soft = 0.025 + 0.05 * t;
    vec2 q = smoothstep(vec2(-soft), vec2(soft), size - abs(hit));
    return q.x * q.y;
  }

  vec3 sheen(vec3 n, float grainValue) {
    vec3 view = normalize(cameraPosition - vWorld);
    // Oil fills the pores unevenly, so the shapes waver along the grain.
    vec3 wavy = normalize(n + vec3(0.0, 0.0, (grainValue - 1.0) * 0.09));
    vec3 ray = reflect(-view, wavy);
    float fresnel = 0.04 + 0.96 * pow(1.0 - clamp(dot(view, wavy), 0.0, 1.0), 5.0);
    vec2 at;
    float sky = pane(ray, glazing, vec2(0.9, 0.74), at);
    // The mullion and the transom cross the reflection too.
    sky *= smoothstep(0.02, 0.08, abs(at.x)) * smoothstep(0.015, 0.06, abs(at.y - 0.12));
    vec3 col = vec3(0.34, 0.44, 1.0) * sky * 0.85;
    col += vec3(2.6, 0.95, 0.2) * pane(ray, hearth, vec2(0.36, 0.26), at) * fire;
    vec3 to = lantern - vWorld;
    float miss = length(cross(to, ray));
    col += vec3(2.2, 1.45, 0.75) * exp(-miss * miss / 0.028) * step(0.0, dot(to, ray)) * lamp;
    return col * fresnel * 1.5;
  }
`;

/** Glass balls: mirrored colour that catches the fire, the lamp and the blue window. One draw call. */
import {
  BufferAttribute,
  type BufferGeometry,
  Color,
  CylinderGeometry,
  Mesh,
  ShaderMaterial,
  SphereGeometry,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { FIRE, LAMP, onFarWall, WINDOW } from "./layout";
import { treeBaubles } from "./tree-shape";

function ball(at: Vector3, color: Color, radius: number): BufferGeometry[] {
  const glass = new SphereGeometry(radius, 9, 7).translate(at.x, at.y, at.z);
  const cap = new CylinderGeometry(radius * 0.26, radius * 0.3, radius * 0.34, 6).translate(
    at.x,
    at.y + radius,
    at.z,
  );
  return [
    [glass, color, 0],
    [cap, new Color(0xc9a15c), 1],
  ].map(([geometry, tint, metal]) => {
    const g = geometry as BufferGeometry;
    const count = g.getAttribute("position").count;
    const data = new Float32Array(count * 4);
    for (let i = 0; i < count; i++)
      data.set([(tint as Color).r, (tint as Color).g, (tint as Color).b, metal as number], i * 4);
    g.setAttribute("color", new BufferAttribute(data, 4));
    g.deleteAttribute("uv");
    return g;
  });
}

export function createBaubles(): { mesh: Mesh; set(fire: number, lamp: number): void } {
  const geometry = mergeGeometries(
    treeBaubles().flatMap((spot, i) => ball(spot.at, spot.color, 0.034 + (i % 3) * 0.006)),
  )!;
  const [wx, wz] = onFarWall((WINDOW.u0 + WINDOW.u1) / 2);
  const fire = { value: 1 };
  const lamp = { value: 1 };
  const material = new ShaderMaterial({
    uniforms: {
      fire,
      lamp,
      fireAt: { value: new Vector3(FIRE.x, FIRE.y, FIRE.z) },
      lampAt: { value: new Vector3(LAMP.x, LAMP.y, LAMP.z) },
      windowAt: { value: new Vector3(wx, (WINDOW.y0 + WINDOW.y1) / 2, wz) },
    },
    vertexShader: /* glsl */ `
      attribute vec4 color;
      varying vec4 tint;
      varying vec3 world, facing;
      void main() {
        tint = color;
        facing = normal;
        world = position;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      uniform float fire, lamp;
      uniform vec3 fireAt, lampAt, windowAt;
      varying vec4 tint;
      varying vec3 world, facing;
      float spot(vec3 r, vec3 to, float tight) {
        return pow(max(dot(r, normalize(to - world)), 0.0), tight);
      }
      void main() {
        vec3 n = normalize(facing);
        vec3 view = normalize(cameraPosition - world);
        vec3 r = reflect(-view, n);
        // A tiny warm room wrapped around the ball: ceiling, floor, hearth, lamp, window.
        vec3 room = mix(vec3(0.09, 0.05, 0.04), vec3(0.3, 0.2, 0.17), smoothstep(-0.4, 0.6, r.y));
        room += vec3(1.5, 0.55, 0.12) * spot(r, fireAt, 14.0) * fire + vec3(0.6, 0.2, 0.05) * spot(r, fireAt, 2.5) * fire;
        room += vec3(2.2, 1.7, 1.1) * spot(r, lampAt, 60.0) * lamp;
        room += vec3(0.25, 0.34, 0.8) * spot(r, windowAt, 8.0);
        float rim = pow(1.0 - max(dot(n, view), 0.0), 3.0);
        vec3 c = tint.rgb * (0.16 + 0.6 * max(dot(n, normalize(lampAt - world)), 0.0) * lamp + 0.3 * max(dot(n, normalize(fireAt - world)), 0.0) * fire);
        c += room * mix(vec3(0.55), tint.rgb * 1.3, 0.55 + tint.a * 0.45) + room * rim * 0.6;
        c += vec3(1.6, 1.4, 1.2) * spot(r, lampAt, 300.0) * lamp;
        gl_FragColor = vec4(c, 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
  return {
    mesh: new Mesh(geometry, material),
    set(f, l) {
      fire.value = f;
      lamp.value = l;
    },
  };
}

/** A snow globe with a tiny lit house: poke it and the snow swirls up, then settles. */
import {
  BufferAttribute,
  type BufferGeometry,
  ConeGeometry,
  Group,
  Mesh,
  MeshBasicMaterial,
  Points,
  ShaderMaterial,
  SphereGeometry,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { Hand, Touchable } from "../contracts";
import { ambience } from "../sound/ambience";
import { lathe, seeded, softBox } from "./geometry";
import { GLOBE, TABLE } from "./layout";
import { shaded } from "./shaded";

const RADIUS = 0.066;
const CENTRE = 0.088;
const FLAKES = 130;

function scene(): BufferGeometry {
  const parts = [
    shaded(
      lathe(
        [
          [0, 0],
          [0.064, 0],
          [0.066, 0.006],
          [0.058, 0.011],
          [0.056, 0.026],
          [0.063, 0.031],
          [0.05, 0.036],
          [0, 0.036],
        ],
        36,
      ),
      0x7a4a30,
    ),
    shaded(
      lathe(
        [
          [0.0585, 0.013],
          [0.0605, 0.018],
          [0.0585, 0.023],
        ],
        36,
      ),
      0xd9ad5f,
    ),
    shaded(
      lathe(
        [
          [0.05, 0.036],
          [0.047, 0.044],
          [0.03, 0.052],
          [0, 0.056],
        ],
        30,
      ),
      0xdfe4f6,
    ),
  ];
  const floor = 0.053;
  parts.push(
    ...softBox(0.028, 0.022, 0.022, 0.001, 1).map((face) =>
      shaded(face.translate(-0.006, floor + 0.011, -0.004), 0xc4634f),
    ),
  );
  parts.push(
    shaded(
      new ConeGeometry(0.024, 0.018, 4)
        .rotateY(Math.PI / 4)
        .translate(-0.006, floor + 0.031, -0.004),
      0xf1f3ff,
    ),
  );
  for (const [x, y] of [
    [-0.012, 0.012],
    [0.001, 0.012],
  ] as const) {
    parts.push(
      ...softBox(0.007, 0.008, 0.001, 0.0002, 1).map((face) =>
        shaded(face.translate(x, floor + y, 0.0075), 0xffc468, true),
      ),
    );
  }
  for (const [x, z, size] of [
    [0.022, 0.006, 1],
    [0.014, -0.022, 0.75],
    [-0.031, 0.012, 0.6],
  ] as const) {
    parts.push(
      shaded(
        new ConeGeometry(0.012 * size, 0.026 * size, 7).translate(x, floor + 0.015 * size, z),
        0x2f5c47,
      ),
    );
    parts.push(
      shaded(
        new ConeGeometry(0.008 * size, 0.016 * size, 7).translate(x, floor + 0.027 * size, z),
        0x4c7a63,
      ),
    );
  }
  return mergeGeometries(parts)!;
}

function snow(stir: { value: number }, spin: { value: number }, time: { value: number }): Points {
  const random = seeded(64);
  const data = Float32Array.from({ length: FLAKES * 3 }, () => random());
  const flakes = new Points();
  flakes.geometry.setAttribute("position", new BufferAttribute(data, 3));
  flakes.material = new ShaderMaterial({
    uniforms: { stir, spin, time },
    transparent: true,
    depthWrite: false,
    vertexShader: /* glsl */ `
      uniform float stir, spin, time;
      void main() {
        // position holds three random numbers per flake.
        float around = position.x * 6.2832;
        float out_ = sqrt(position.y);
        // Flakes leave the ground at different moments and the heavy ones land first.
        float up = smoothstep(0.0, 1.0, clamp(stir * 1.7 - position.z * 0.7, 0.0, 1.0));
        float drift = fract(position.z * 7.0 - time * (0.05 + position.x * 0.04));
        // A few never quite settle.
        if (position.z > 0.86) up = max(up, drift * 0.8);
        float lift = up * (0.012 + fract(position.y * 13.0) * 0.078);
        float a = around + spin * (1.4 - out_ * 0.7) + up * sin(time * 1.3 + position.z * 30.0) * 0.4;
        float reach = out_ * mix(0.045, sqrt(max(0.0, 0.0034 - pow(0.05 + lift - ${CENTRE.toFixed(3)}, 2.0))), up);
        vec3 p = vec3(cos(a) * reach, 0.047 + (1.0 - out_ * out_) * 0.009 + lift, sin(a) * reach);
        vec4 view = modelViewMatrix * vec4(p, 1.0);
        gl_Position = projectionMatrix * view;
        gl_PointSize = max(1.5, 0.0042 * projectionMatrix[1][1] * 500.0 / -view.z);
      }`,
    fragmentShader: /* glsl */ `
      void main() {
        float a = smoothstep(0.5, 0.15, length(gl_PointCoord - 0.5));
        gl_FragColor = vec4(0.94, 0.95, 1.0, a);
      }`,
  });
  flakes.frustumCulled = false;
  return flakes;
}

function glass(hover: { value: number }): Mesh {
  const material = new ShaderMaterial({
    uniforms: { hover },
    transparent: true,
    depthWrite: false,
    premultipliedAlpha: true,
    vertexShader: /* glsl */ `
      varying vec3 facing, toEye;
      void main() {
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        facing = normalMatrix * normal;
        toEye = -view.xyz;
        gl_Position = projectionMatrix * view;
      }`,
    fragmentShader: /* glsl */ `
      uniform float hover;
      varying vec3 facing, toEye;
      void main() {
        vec3 n = normalize(facing);
        vec3 v = normalize(toEye);
        float rim = pow(1.0 - max(dot(n, v), 0.0), 2.2);
        vec3 r = reflect(-v, n);
        float key = pow(max(dot(r, normalize(vec3(0.35, 0.8, 0.45))), 0.0), 70.0);
        float hearth = pow(max(dot(r, normalize(vec3(-0.75, 0.1, 0.4))), 0.0), 16.0);
        vec3 c = vec3(0.45, 0.55, 0.95) * rim * (0.55 + hover * 0.5) + vec3(1.0, 0.93, 0.82) * key + vec3(1.0, 0.45, 0.12) * hearth * 0.6;
        gl_FragColor = vec4(c, rim * 0.22 + key * 0.5);
        #include <colorspace_fragment>
      }`,
  });
  const mesh = new Mesh(new SphereGeometry(RADIUS, 32, 20), material);
  mesh.position.y = CENTRE;
  mesh.renderOrder = 3;
  return mesh;
}

export interface SnowGlobe {
  group: Group;
  touchable: Touchable;
  update(time: number, dt: number): void;
}

export function createGlobe(): SnowGlobe {
  const stir = { value: 0 };
  const spin = { value: 0 };
  const time = { value: 0 };
  const hover = { value: 0 };
  const group = new Group();
  group.position.set(GLOBE.x, TABLE.y, GLOBE.z);
  const inside = new Mesh(scene(), new MeshBasicMaterial({ vertexColors: true }));
  const hit = new Mesh(
    new SphereGeometry(RADIUS + 0.006, 12, 8),
    new MeshBasicMaterial({ visible: false }),
  );
  hit.position.y = CENTRE;
  group.add(inside, snow(stir, spin, time), glass(hover), hit);

  let speed = 0;
  let pointed = false;
  let buzz = 0;
  const shake = (hand: Hand): void => {
    stir.value = 1;
    // It turns the way the hand came from.
    speed = hand.tip.x < hand.previousTip.x ? -7 : 7;
    ambience.chime();
    hand.haptic(0.55, 40);
  };
  return {
    group,
    touchable: {
      object: hit,
      press: shake,
      hold(hand, held) {
        stir.value = Math.max(stir.value, 0.85);
        speed = Math.sign(speed || 1) * Math.max(Math.abs(speed), 4);
        if (held >= buzz) {
          hand.haptic(0.14, 30);
          buzz = held + 0.22;
        }
      },
      release() {
        buzz = 0;
      },
      hover(hand) {
        pointed = hand !== undefined;
        hand?.haptic(0.08, 15);
      },
    },
    update(now, dt) {
      time.value = now;
      stir.value *= Math.exp(-dt * 0.32);
      speed *= Math.exp(-dt * 0.55);
      spin.value += speed * dt;
      hover.value += ((pointed ? 1 : 0) - hover.value) * Math.min(1, dt * 12);
    },
  };
}

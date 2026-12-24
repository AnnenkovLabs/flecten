// Brass bells that hang over the track, left and right, to be rung by a hand going through them.
import {
  type BufferGeometry,
  Color,
  CylinderGeometry,
  DynamicDrawUsage,
  InstancedMesh,
  LatheGeometry,
  Matrix4,
  Quaternion,
  ShaderMaterial,
  SphereGeometry,
  TorusGeometry,
  Vector2,
  Vector3,
} from "three";
import type { Frame } from "../contracts";
import { FINISH } from "../room/glsl";
import { type Halos, RING } from "./halos";
import { WOOL } from "./material";
import { join, part } from "./shapes";
import { ahead, FLIGHT, smooth } from "./track";
import type { Kit, Place, Target } from "./types";

const COUNT = 10;
/** From the middle of the bell to a hand that rings it. */
const REACH = 0.18;
export const BRASS = new Color(0xffc44d);

function bell(): BufferGeometry {
  const body = new LatheGeometry(
    [
      [0.108, -0.085],
      [0.112, -0.07],
      [0.082, -0.045],
      [0.068, 0.02],
      [0.052, 0.062],
      [0.022, 0.08],
      [0.001, 0.083],
    ].map(([x, y]) => new Vector2(x, y)),
    20,
  );
  const white = new Color(1, 1, 1);
  return join([
    part(body, white),
    part(
      new TorusGeometry(0.108, 0.01, 5, 24).rotateX(Math.PI / 2).translate(0, -0.082, 0),
      white,
      1.2,
    ),
    part(new TorusGeometry(0.02, 0.007, 5, 12).translate(0, 0.1, 0), white, 0.8),
    part(new SphereGeometry(0.028, 8, 6).translate(0, -0.095, 0), white, 0.7),
    part(new CylinderGeometry(0.006, 0.006, 0.26, 5).translate(0, 0.24, 0), WOOL.coral, 0.9),
    ...[-1, 1].map((side) =>
      part(
        new SphereGeometry(0.03, 8, 6)
          .scale(1.2, 0.6, 0.4)
          .rotateZ(side * 0.5)
          .translate(side * 0.033, 0.12, 0),
        WOOL.coral,
      ),
    ),
  ]);
}

function brass(): ShaderMaterial {
  return new ShaderMaterial({
    vertexColors: true,
    vertexShader: /* glsl */ `
      varying vec3 vTone, vNormal, vView;
      void main() {
        mat4 world = modelMatrix * instanceMatrix;
        vec4 at = world * vec4(position, 1.0);
        // The ribbon keeps its own red.
        float grey = step(abs(color.r - color.g) + abs(color.g - color.b), 0.002);
        vTone = mix(color.rgb, color.rgb * instanceColor, grey);
        vNormal = mat3(world) * normal;
        vView = cameraPosition - at.xyz;
        gl_Position = projectionMatrix * viewMatrix * at;
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 vTone, vNormal, vView;
      void main() {
        vec3 n = normalize(vNormal);
        vec3 v = normalize(vView);
        vec3 r = reflect(-v, n);
        float key = clamp(dot(n, vec3(0.3, 0.75, 0.58)) * 0.55 + 0.5, 0.0, 1.0);
        vec3 col = vTone * (0.22 + 0.85 * key * key);
        col += vec3(1.0, 0.92, 0.7) * pow(max(dot(r, vec3(0.3, 0.75, 0.58)), 0.0), 22.0) * 1.1;
        col += vTone * smoothstep(-0.35, 0.0, r.y) * smoothstep(0.4, 0.05, r.y) * 0.7;
        col += (vTone + 0.2) * pow(1.0 - abs(dot(n, v)), 2.5);
        gl_FragColor = vec4(col, 1.0);
        ${FINISH}
      }`,
  });
}

interface Hung {
  live: boolean;
  at: number;
  side: -1 | 1;
  rung: number;
  /** Seconds since it was last set swinging, which way, and whether a hand is still at it. */
  swung: number;
  way: number;
  touched: boolean;
  missed: boolean;
  position: Vector3;
}

export interface Bells {
  object: InstancedMesh;
  /** `at` is the song second at which it is beside the person. */
  add(at: number, side: -1 | 1): void;
  /** `pace` slows their way down the track; `tone` is brass, gold or coral. */
  update(
    frame: Frame,
    at: number,
    pace: number,
    place: Place,
    halos: Halos,
    tone: Color,
    tune: number,
  ): void;
  targets(into: Target[], count: number, at: number): number;
  clear(): void;
}

export function createBells(kit: Kit): Bells {
  const object = new InstancedMesh(bell(), brass(), COUNT);
  object.instanceMatrix.setUsage(DynamicDrawUsage);
  object.frustumCulled = false;
  object.setColorAt(0, BRASS);
  object.count = 0;
  const pool: Hung[] = Array.from({ length: COUNT }, () => ({
    live: false,
    at: 0,
    side: 1,
    rung: -1,
    swung: 9,
    way: 1,
    touched: false,
    missed: false,
    position: new Vector3(),
  }));
  const matrix = new Matrix4();
  const turn = new Quaternion();
  const axis = new Vector3(0, 0, 1);
  const size = new Vector3();
  const pivot = new Vector3();
  const hand = new Vector3();

  const rings = (bellAt: Vector3, frame: Frame): number => {
    for (let i = 0; i < 2; i++) {
      const input = frame.hands[i]!;
      if (!input.active) continue;
      hand.setFromMatrixPosition(input.grip);
      if (hand.distanceTo(bellAt) < REACH || input.tip.distanceTo(bellAt) < REACH) return i;
      hand.lerpVectors(input.previousTip, input.tip, 0.5);
      if (hand.distanceTo(bellAt) < REACH) return i;
    }
    return -1;
  };

  return {
    object,
    add(at, side) {
      const slot = pool.find((b) => !b.live);
      if (slot)
        Object.assign(slot, {
          live: true,
          at,
          side,
          rung: -1,
          swung: 9,
          touched: false,
          missed: false,
        });
    },
    update(frame, at, pace, place, halos, tone, tune) {
      const plane = place.head.z - 0.46;
      let drawn = 0;
      for (const it of pool) {
        const due = it.at - at;
        if (!it.live || due * pace > FLIGHT) continue;
        it.position.set(
          place.spot.x + it.side * 0.44,
          place.eye + (place.seated ? 0.2 : 0.28),
          plane - ahead(due * pace),
        );
        const past = it.position.z - plane;
        if (it.position.z > place.head.z + 0.35) {
          it.live = false;
          continue;
        }
        const by = rings(it.position, frame);
        const inTime = it.rung < 0 && Math.abs(past) < 0.3;
        // Any touch swings it the way the hand was going, in time or not.
        it.swung += frame.dt;
        if (by >= 0 && !it.touched) {
          const { tip, previousTip } = frame.hands[by]!;
          it.swung = 0;
          it.way = Math.sign(tip.x - previousTip.x) || it.side;
          if (!inTime) {
            kit.effects.play("ring", 0.25, 0, tune * (it.side < 0 ? 1 : 1.5));
            kit.buzz(by, "tick");
          }
        }
        it.touched = by >= 0;
        if (it.rung >= 0) it.rung += frame.dt;
        else if (inTime) {
          if (by >= 0) {
            it.rung = 0;
            kit.points.hit(1, 60, it.position);
            kit.arena.hit(by, 0.8, it.position);
            kit.effects.play("ring", 0.8, 0, tune * (it.side < 0 ? 1 : 1.5));
            kit.buzz(by, "cut", 1);
            kit.fibres.burst(it.position, tone === BRASS ? WOOL.amber : tone, 24, 1.3);
          }
        } else if (past > 0.3 && !it.missed) {
          it.missed = true;
          kit.points.miss();
          kit.arena.miss();
        }
        const rung = it.rung >= 0 ? it.rung : 9;
        const swing = Math.sin(it.swung * 17) * Math.exp(-it.swung * 3.5) * 0.9 * it.way;
        turn.setFromAxisAngle(axis, swing + Math.sin(at * 2 + it.side) * 0.06);
        const scale = 1 - smooth((it.position.z - plane - 0.1) / 0.5);
        // It hangs and swings from the bow above it.
        pivot.set(0, -0.12, 0).applyQuaternion(turn);
        pivot.add(it.position).y += 0.12;
        object.setMatrixAt(drawn, matrix.compose(pivot, turn, size.setScalar(scale)));
        object.setColorAt(drawn++, tone);
        halos.add(it.position, 0.26, tone, (it.rung >= 0 ? 0.3 : 0.5) * scale);
        if (it.rung >= 0 && rung < 0.4)
          halos.add(it.position, 0.16 + rung * 0.9, tone, (1 - rung / 0.4) * scale, RING);
      }
      object.count = drawn;
      object.visible = drawn > 0;
      object.instanceMatrix.needsUpdate = true;
      if (object.instanceColor) object.instanceColor.needsUpdate = true;
    },
    targets(into, count, at) {
      let n = count;
      for (const it of pool) {
        if (!it.live || it.rung >= 0 || it.missed) continue;
        into[n] ??= { kind: "bell", position: new Vector3(), hand: 0, angle: 0, due: 0 };
        const target = into[n++]!;
        target.kind = "bell";
        target.position.copy(it.position);
        target.hand = it.side < 0 ? 0 : 1;
        target.due = it.at - at;
      }
      return n;
    },
    clear() {
      for (const it of pool) it.live = false;
      object.count = 0;
      object.visible = false;
    },
  };
}

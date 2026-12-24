// What a cut throws, all in the same frame: the sheet along the blade, drops, the mist, and the heavy
// gouts that fly on and paint the wall.
import { Color, Vector3 } from "three";
import { seeded } from "../random";
import type { Kit } from "../types";
import type { Juice } from "./juice";
import { girth, type Kind } from "./kinds";
import type { Ribbons } from "./ribbons";

export interface Splash {
  /** A blade went through `kind` at `at` along `swing`; `edge` runs from its hilt to its tip. */
  cut(kind: Kind, at: Vector3, swing: Vector3, edge: Vector3, speed: number, share: number): void;
  /** `count` gouts from `at` that fly to the wall, spread round the way they are aimed. */
  paint(at: Vector3, swing: Vector3, tone: Color, count: number, size: number, wide: number): void;
  /** Juice bursting every way. */
  burst(at: Vector3, tone: Color, count: number, speed: number, stain: number, glow?: number): void;
  /** Landing drops are heard, but not each one. */
  landed(size: number): void;
  update(dt: number): void;
}

export function createSplash(
  kit: Kit,
  juice: Juice,
  ribbons: Ribbons,
  /** The middle of the stage. */
  spot: Vector3,
): Splash {
  const random = seeded(907);
  const spread = (): number => random() * 2 - 1;
  const tone = new Color();
  const velocity = new Vector3();
  const from = new Vector3();
  const lift = new Vector3();
  const out = new Vector3();
  const shade = new Color();
  let heard = 0;

  const paint: Splash["paint"] = (at, swing, colour, count, size, wide) => {
    for (let i = 0; i < count; i++) {
      // Thrown past the cut and left to fly: where it falls, on the wall, the lanterns or the floor, it stays.
      const angle =
        Math.atan2(at.x - spot.x, -(at.z - spot.z)) + spread() * wide * 1.6 + swing.x * 0.4;
      const rise = -0.3 + random() * 1.15 + swing.y * 0.25;
      velocity
        .set(Math.sin(angle) * Math.cos(rise), Math.sin(rise), -Math.cos(angle) * Math.cos(rise))
        .multiplyScalar(3.6 + random() * 2.6);
      // The stroke carries it sideways, which the streaks then show.
      velocity.addScaledVector(swing, 0.9);
      from.copy(at).addScaledVector(velocity, 0.012);
      // No two stains of one juice quite alike.
      shade.copy(colour).offsetHSL(spread() * 0.015, 0, spread() * 0.07);
      juice.drop(from, velocity, shade, 0.016 + size * 0.04, size * (0.55 + random() * 0.9));
      // Small ones trail it.
      for (let k = 0; k < 3; k++) {
        out.copy(velocity).multiplyScalar(0.72 + random() * 0.24);
        out.x += spread() * 0.5;
        out.y += spread() * 0.5;
        juice.drop(from, out, colour, 0.007 + random() * 0.007, k === 0 ? 0.035 : 0);
      }
    }
  };

  const burst: Splash["burst"] = (at, colour, count, speed, stain, glow = 0) => {
    for (let i = 0; i < count; i++) {
      velocity.set(spread(), spread() * 0.8 + 0.45, spread()).normalize();
      velocity.multiplyScalar(speed * (0.35 + random() * 0.9));
      juice.drop(at, velocity, colour, 0.005 + random() * 0.009, i % 6 === 0 ? stain : 0, glow);
    }
  };

  return {
    paint,
    burst,
    cut(kind, at, swing, edge, speed, share) {
      tone.set(kind.juice);
      const big = kind.big;
      const radius = girth(kind);
      const part = 0.4 + 0.6 * share;
      // Bent towards the eyes, so a flat stroke does not leave a sheet seen edge on.
      lift.copy(edge).addScaledVector(swing, -edge.dot(swing)).normalize();
      const length = (0.12 + 1.6 * radius) * part;
      const width = (0.04 + 0.6 * radius) * part;
      ribbons.throw(at, swing, lift, speed, length, width, tone);
      if (big > 0 && share > 0.5) {
        out.copy(swing).negate();
        ribbons.throw(at, out, lift, speed * 0.3, length * 0.6, width * 0.8, tone);
      }
      const count = Math.round((18 + 11 * big) * share);
      for (let i = 0; i < count; i++) {
        velocity
          .copy(swing)
          .multiplyScalar(speed * (0.05 + random() * 0.32))
          .addScaledVector(lift, spread() * 1.5);
        velocity.x += spread() * 1.5;
        velocity.y += spread() * 1.3 + 0.8;
        velocity.z += spread() * 1.3 - 0.5;
        from
          .copy(at)
          .addScaledVector(lift, spread() * radius)
          .addScaledVector(velocity, 0.022);
        juice.drop(
          from,
          velocity,
          tone,
          (0.0045 + random() ** 3 * 0.02) * (0.75 + 2.5 * radius),
          i % 7 === 0 ? 0.03 + random() * 0.05 : 0,
        );
      }
      for (let i = 0; i < 6; i++) {
        velocity.set(spread(), spread(), spread()).multiplyScalar(0.9).addScaledVector(swing, 1.3);
        from.copy(at).addScaledVector(velocity, 0.025);
        juice.puff(from, velocity, tone, 0.03 + 0.4 * radius, 0.2 + random() * 0.16, 0.6 * share);
      }
      if (share > 0.4)
        paint(
          at,
          swing,
          tone,
          big === 2 ? 2 : 1,
          [0.14, 0.19, 0.28][big]! * share,
          0.36 + 0.12 * big,
        );
    },
    landed(size) {
      if (heard > 0 || size < 0.05) return;
      heard = 0.07;
      kit.effects.play(
        "splat",
        Math.min(0.55, 0.15 + size * 1.6),
        0,
        1.35 - Math.min(0.6, size * 2),
      );
    },
    update(dt) {
      heard -= dt;
    },
  };
}

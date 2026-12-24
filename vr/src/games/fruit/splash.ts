// What a cut throws, all in the same frame: the sheet along the blade, drops, the mist, and the heavy
// gouts that fly on and paint the wall.
import { Color, Vector3 } from "three";
import { seeded } from "../random";
import type { Kit } from "../types";
import type { Juice } from "./juice";
import type { Kind } from "./kinds";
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
      const size = (0.75 + 0.45 * big) * share;
      // Bent towards the eyes, so a flat stroke does not leave a sheet seen edge on.
      lift.copy(edge).addScaledVector(swing, -edge.dot(swing)).normalize();
      ribbons.throw(at, swing, lift, speed, 0.2 + 0.11 * size, 0.07 + 0.06 * size, tone);
      if (big > 0 && share > 0.5) {
        out.copy(swing).negate();
        ribbons.throw(at, out, lift, speed * 0.3, 0.14 + 0.05 * big, 0.06 + 0.03 * big, tone);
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
          .addScaledVector(lift, spread() * kind.r)
          .addScaledVector(velocity, 0.022);
        juice.drop(
          from,
          velocity,
          tone,
          (0.0045 + random() ** 3 * 0.02) * (0.85 + 0.15 * big),
          i % 7 === 0 ? 0.03 + random() * 0.05 : 0,
        );
      }
      for (let i = 0; i < 6; i++) {
        velocity.set(spread(), spread(), spread()).multiplyScalar(0.9).addScaledVector(swing, 1.3);
        from.copy(at).addScaledVector(velocity, 0.025);
        juice.puff(from, velocity, tone, 0.05 + 0.03 * big, 0.2 + random() * 0.16, 0.75 * share);
      }
      if (share > 0.4)
        paint(
          at,
          swing,
          tone,
          big === 2 ? 3 : 1 + big,
          [0.16, 0.23, 0.36][big]! * share,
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

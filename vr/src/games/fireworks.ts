// Fireworks over the track: shells of lights that open, hang and fall.
import { Color, Vector3 } from "three";
import type { Effects } from "../sound/effects";
import { BULB, type Halos } from "./halos";

const SPARKS = 36;
const LIFE = 1.4;
const WHITE = new Color(1, 0.96, 0.85);

/** Spread evenly over a ball. */
const WAYS = Array.from({ length: SPARKS }, (_, i) => {
  const y = 1 - (2 * (i + 0.5)) / SPARKS;
  const around = i * 2.39996;
  const flat = Math.sqrt(1 - y * y);
  return new Vector3(Math.cos(around) * flat, y, Math.sin(around) * flat);
});

export interface Fireworks {
  /** A shell of `size` metres that opens in `delay` seconds. */
  launch(at: Vector3, tone: Color, size: number, delay: number): void;
  update(dt: number, halos: Halos): void;
  clear(): void;
}

export function createFireworks(effects: Effects): Fireworks {
  const shells = Array.from({ length: 6 }, () => ({
    at: new Vector3(),
    tone: WHITE,
    size: 1,
    age: LIFE,
    open: false,
  }));
  const spark = new Vector3();
  let next = 0;
  return {
    launch(at, tone, size, delay) {
      const shell = shells[next++ % shells.length]!;
      shell.at.copy(at);
      shell.tone = tone;
      shell.size = size;
      shell.age = -delay;
      shell.open = false;
    },
    update(dt, halos) {
      for (const shell of shells) {
        if (shell.age >= LIFE) continue;
        shell.age += dt;
        const age = shell.age;
        if (age < 0 || age >= LIFE) continue;
        if (!shell.open) {
          shell.open = true;
          effects.play("boom", 0.55, 0, 0.9 + 0.25 * (next % 3) * 0.5);
        }
        const out = shell.size * (1 - Math.exp(-age * 4));
        const left = 1 - age / LIFE;
        WAYS.forEach((way, i) => {
          spark.copy(shell.at).addScaledVector(way, out * (i % 3 === 0 ? 0.62 : 1));
          spark.y -= 0.3 * shell.size * age * age;
          const twinkle = age > 0.6 && (i + Math.floor(age * 14)) % 3 === 0 ? 0.3 : 1;
          halos.add(
            spark,
            shell.size * (0.07 + 0.08 * left),
            i % 4 === 0 ? WHITE : shell.tone,
            Math.min(1, left * 1.8) * twinkle,
            BULB,
          );
        });
        if (age < 0.2) halos.add(shell.at, shell.size * 1.2, shell.tone, 0.8 * (1 - age / 0.2));
      }
    },
    clear() {
      for (const shell of shells) shell.age = LIFE;
    },
  };
}

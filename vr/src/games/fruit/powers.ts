// What the three bananas and a hot streak change: the lamps, frost, gold, slow time and the extra fruit.
import { Color, Vector3 } from "three";
import type { Frame } from "../../contracts";
import { seeded } from "../random";
import type { Kit } from "../types";
import type { Juice } from "./juice";
import type { Power } from "./kinds";
import { LIGHT } from "./light";
import type { Splash } from "./splash";
import { extra, type Throw, walk } from "./waves";

const SECONDS = 7;
const LAMP = [1, 0.62, 0.28] as const;

export interface Powers {
  readonly ice: boolean;
  /** 2 while the violet banana lasts. */
  readonly doubled: 1 | 2;
  readonly heat: number;
  start(which: Power, where: Vector3): void;
  /** One more sweep of three or more. */
  warm(): void;
  /** A bomb takes the streak's heat with it. */
  cool(): void;
  update(frame: Frame, dt: number): void;
  /** What the composed figures do not throw: a frenzy pours, a hot streak adds its own. */
  pour(dt: number, clock: number, beat: number, launch: (what: Throw) => void): void;
  clear(): void;
}

export function createPowers(
  kit: Kit,
  { juice, splash }: { juice: Juice; splash: Splash },
): Powers {
  const random = seeded(29);
  const left: Record<Power, number> = { ice: 0, frenzy: 0, double: 0 };
  const tone = new Color();
  const breath = new Color(0xcfe8ff);
  const ember = new Color(0xff6a10);
  const fleck = new Color(0xffd23c);
  let rising = 0;
  const at = new Vector3();
  const velocity = new Vector3();
  let heat = 0;
  let cooling = 0;
  let pouring = 0;
  let poured = 0;
  let breathing = 0;

  return {
    get ice() {
      return left.ice > 0;
    },
    get doubled() {
      return left.double > 0 ? 2 : 1;
    },
    get heat() {
      return heat;
    },
    start(which, where) {
      left[which] = SECONDS;
      tone.set(which === "ice" ? 0xbfeaff : which === "frenzy" ? 0xffa21c : 0xffd45c);
      splash.burst(where, tone, 70, 2.6, 0.05, 0.9);
      kit.effects.play("swell", 0.6, 0, which === "ice" ? 1.5 : 1);
      kit.effects.play(which === "ice" ? "ring" : "chain", 0.8, 0, which === "double" ? 1.5 : 1);
      if (which === "double") kit.points.gold(true);
      kit.cheer();
    },
    warm() {
      heat = Math.min(3, heat + 1);
      cooling = 9;
    },
    cool() {
      heat = 0;
    },
    update(frame, dt) {
      for (const which of Object.keys(left) as Power[]) left[which] = Math.max(0, left[which] - dt);
      if (left.double === 0) kit.points.gold(false);
      const ease = 1 - Math.exp(-frame.dt * 4);
      LIGHT.frost.value += ((left.ice > 0 ? 1 : 0) - LIGHT.frost.value) * ease * 0.6;
      LIGHT.gold.value += ((left.double > 0 ? 1 : 0) - LIGHT.gold.value) * ease;
      cooling -= dt;
      if (cooling <= 0 && heat > 0) {
        heat--;
        cooling = 9;
      }
      const fire = left.frenzy > 0 ? 1 : 0;
      const warm = 1 + 0.16 * heat + 0.55 * fire;
      const lamp = LIGHT.lamp.value;
      lamp.r += (LAMP[0] * warm - lamp.r) * ease;
      lamp.g += (LAMP[1] * warm * (1 - 0.04 * heat - 0.3 * fire) - lamp.g) * ease;
      lamp.b += (LAMP[2] - lamp.b) * ease;
      // Embers climb from behind the ledge in a frenzy, gold flecks while it counts double.
      rising -= dt;
      if ((fire || left.double > 0) && rising <= 0) {
        rising = 0.025;
        const turn = (random() - 0.5) * 2.4;
        at.set(Math.sin(turn) * 1.7, -frame.head.position.y + 0.1, -Math.cos(turn) * 1.7);
        at.add(frame.head.position);
        velocity.set((random() - 0.5) * 0.4, 2.2 + random() * 1.6, (random() - 0.5) * 0.4);
        juice.drop(at, velocity, fire ? ember : fleck, 0.004 + random() * 0.006, 0, 1.7);
      }
      breathing -= dt;
      if (left.ice > 0 && breathing <= 0) {
        breathing = 0.14;
        at.set((random() - 0.5) * 1.6, -0.25 - random() * 0.5, -0.8 - random() * 0.5).add(
          frame.head.position,
        );
        velocity.set((random() - 0.5) * 0.3, 0.12, 0.1);
        juice.puff(at, velocity, breath, 0.08, 1.2, 0.13);
      }
    },
    pour(dt, clock, tempo, launch) {
      pouring -= dt;
      const beat = walk(tempo);
      const gap = left.frenzy > 0 ? beat / 2 : heat > 0 ? (beat * 16) / heat : 0;
      if (!gap) pouring = Math.max(pouring, beat);
      else if (pouring <= 0) {
        pouring = gap;
        launch(extra(clock, poured++ % 2 ? 1 : -1, random));
      }
    },
    clear() {
      left.ice = left.frenzy = left.double = 0;
      heat = cooling = pouring = poured = breathing = rising = 0;
      LIGHT.frost.value = LIGHT.gold.value = 0;
      LIGHT.lamp.value.setRGB(...LAMP);
    },
  };
}

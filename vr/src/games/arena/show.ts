// The light show: which lamps flash, fade, hold or go dark for what is heard. All its decisions are here.
import { Color } from "three";
import { PHRASE } from "../songs";
import { ARCHES } from "./layout";
import type { Heard, Part } from "./listen";
import { ACCENT, AMBER, IRIS, type Shared } from "./shared";

/** What each group holds and how hard it answers, part by part. */
const LOOK: Record<
  Part,
  {
    arch: number;
    deck: number;
    kick: number;
    side: number;
    snare: number;
    accent: number;
    sky: number;
  }
> = {
  intro: { arch: 0.03, deck: 0.1, kick: 0.35, side: 0, snare: 0, accent: 0.6, sky: 0.07 },
  verse: { arch: 0.05, deck: 0.18, kick: 0.55, side: 0.02, snare: 0.55, accent: 0.75, sky: 0.14 },
  build: { arch: 0.08, deck: 0.22, kick: 0.7, side: 0.08, snare: 0.6, accent: 0.8, sky: 0.2 },
  drop: { arch: 0.04, deck: 0.2, kick: 1, side: 0.03, snare: 1.5, accent: 0.6, sky: 1 },
  break: { arch: 0, deck: 0.04, kick: 0, side: 0, snare: 0, accent: 0.55, sky: 0.06 },
  outro: { arch: 0.04, deck: 0.1, kick: 0.4, side: 0.05, snare: 0.5, accent: 0.6, sky: 0.3 },
};
/** Seconds between two flashes of anything large: never more than three a second. */
const GAP = 0.34;
/** The sky fills half the view: it swells no more than twice a second. */
const SKY_GAP = 0.5;
/** How hard the arches answer a kick with a wave, near to far, and the seconds from one arch to the next. */
const WAVE: Partial<Record<Part, number>> = { build: 0.5, drop: 1.5 };
const RUN = 0.028;
/** A drop takes a new colour with each phrase. */
const DROPS = [ACCENT, IRIS, AMBER];
/** The sky between two kicks of a drop (a seventh of the light looks about a third as bright), and the seconds a
 * kick takes to die away in it. */
const BETWEEN = 0.14;
const SWELL = 0.4;

interface Lamp {
  level: number;
  floor: number;
  rate: number;
}
const lamp = (): Lamp => ({ level: 0, floor: 0, rate: 4 });
/** Bright, then settle on the floor it holds: black when that is 0. */
const flash = (it: Lamp, peak: number, rate: number): void => {
  it.level = Math.max(it.level, peak);
  it.rate = rate;
};
const settle = (it: Lamp, dt: number): number => {
  it.level = it.floor + (it.level - it.floor) * Math.exp(-it.rate * dt);
  return it.level;
};
const off = (it: Lamp): void => {
  it.level = it.floor = 0;
};
const towards = (value: number, goal: number, dt: number, seconds: number): number =>
  value + (goal - value) * (1 - Math.exp(-dt / seconds));
/** Where arch `i` stands after `step` turns: in a drop one shape after the other, each plain to see. */
const roll = (step: number, i: number, drop: boolean): number =>
  drop
    ? [0, 0.45, i % 2 ? 0.45 : 0, (i + 2) * -0.15][step % 4]!
    : 0.27 * Math.sin(step * 1.35 + i * 0.55);

export function createShow(shared: Shared) {
  const arches = Array.from({ length: ARCHES.count }, lamp);
  const sides = [lamp(), lamp()] as const;
  const goal = new Color();
  const cast = new Color();
  let kick = 0;
  let snare = 0;
  let accent = 0;
  let side = 0;
  let sided = 9;
  let next = 0;
  let bar = 0;
  let turns = 0;
  const from = new Array<number>(ARCHES.count).fill(0);
  const to = new Array<number>(ARCHES.count).fill(0);
  let kicks = 9;
  let black = false;
  /** The phrase the latest drop began with: its colours are counted from there. */
  let dropped = 0;
  let turned = 9;
  let sky = 0;

  return {
    /** The last beat before a drop: what is not sword or cube goes dark with the lamps. */
    get black() {
      return black;
    },
    reset() {
      for (const it of arches) off(it);
      for (const it of sides) off(it);
      kick = snare = accent = sky = turns = bar = next = side = 0;
      sided = turned = kicks = 9;
      black = false;
      dropped = 0;
      from.fill(0);
      to.fill(0);
      shared.pulse.value.set(9, 0);
    },
    /** `dim` 0 to 1 takes the lamps down: after a miss, or while a question is open. */
    update(heard: Heard, dt: number, dim: number): void {
      const { section, rise } = heard;
      const look = LOOK[section];
      const drop = section === "drop";
      // The last beat before the drop: everything but the swords and the cubes goes out.
      black = !drop && rise > 0 && heard.untilNext < 0.45;
      const kicked = heard.kick > kick + 0.3;
      const snared = heard.snare > snare + 0.3;
      const noted = heard.accent > accent + 0.3;
      kick = heard.kick;
      snare = heard.snare;
      accent = heard.accent;

      shared.pulse.value.x += dt;
      if (kicked && look.kick > 0) shared.pulse.value.set(0, look.kick);
      kicks += dt;
      if (kicked && kicks >= SKY_GAP) kicks = 0;
      sided += dt;
      if (snared && look.snare > 0 && sided >= GAP) {
        flash(sides[side]!, look.snare, 5);
        side = 1 - side;
        sided = 0;
      }
      if (noted) {
        flash(arches[next]!, look.accent, drop ? 3.5 : 2.5);
        next = (next + 1) % ARCHES.count;
      }
      // Arches turn on the bar, twice as often while a build narrows in.
      const now = Math.floor(heard.beat / (rise > 0.5 && !drop ? 2 : 4));
      const stepped = now !== bar;
      bar = now;
      turned += dt;
      if (stepped && turned > 0.7) {
        turns++;
        turned = 0;
        for (let i = 0; i < ARCHES.count; i++) {
          from[i] = shared.turn.value[i]!;
          to[i] = roll(turns, i, drop);
        }
      }
      if (heard.drop) {
        dropped = Math.round(heard.beat / PHRASE);
        for (const it of arches) flash(it, 1.5, 2);
        for (const it of sides) flash(it, 1.3, 2);
        sky = 1.25;
      }

      for (let i = 0; i < ARCHES.count; i++) {
        const it = arches[i]!;
        // A build lights them from near to far.
        it.floor = look.arch + (rise > i / ARCHES.count ? rise * 0.3 : 0);
        if (black) off(it);
        const run = shared.pulse.value.x - i * RUN;
        const wave = !black && run >= 0 ? Math.max(0, 1 - run / 0.22) * (WAVE[section] ?? 0) : 0;
        shared.arch.value[i] = Math.max(settle(it, dt), wave) * dim;
        const k = Math.max(0, Math.min(1, (turned - i * 0.02) / 0.22));
        shared.turn.value[i] = from[i]! + (to[i]! - from[i]!) * k * k * (3 - 2 * k);
      }
      for (let i = 0; i < 2; i++) {
        const it = sides[i]!;
        it.floor = look.side + rise * 0.14;
        if (black) off(it);
        shared.sides.value.setComponent(i, settle(it, dt) * dim);
      }
      shared.narrow.value = towards(shared.narrow.value, drop ? 0 : rise, dt, 0.2);
      shared.sweep.value += dt * (drop ? 1.5 : 0.22 + 1.6 * rise);
      shared.deck.value = black ? 0 : (look.deck + rise * 0.3) * dim;
      if (black) shared.pulse.value.y = 0;

      const fall = Math.max(0, 1 - kicks / SWELL);
      const breath = drop
        ? BETWEEN + (1 - BETWEEN) * fall * fall * (3 - 2 * fall)
        : 1 + 0.08 * Math.sin(shared.time.value * 0.8);
      sky = black ? 0 : towards(sky, look.sky + rise * 0.2, dt, sky < look.sky ? 0.15 : 0.7);
      shared.sky.value = sky * breath * dim;
      // Iris and amber take the bars in turn; a drop has its own colours, the accent first.
      const phrase = Math.max(0, Math.floor(heard.beat / PHRASE) - dropped);
      const own = DROPS[phrase % DROPS.length]!;
      goal.copy(drop ? own : section === "build" && Math.floor(heard.beat / 4) % 2 ? AMBER : IRIS);
      shared.tone.value.lerp(goal, heard.drop || stepped ? 1 : 1 - Math.exp(-dt / 0.25));
      shared.high.value.lerp(drop ? own : IRIS, 1 - Math.exp(-dt / 0.15));

      let mean = 0;
      for (const level of shared.arch.value) mean += level / ARCHES.count;
      for (let i = 0; i < 2; i++) {
        const wash = shared.wash.value[i]!;
        wash.copy(i === 0 ? IRIS : AMBER).multiplyScalar(shared.sides.value.getComponent(i) * 0.09);
        wash.add(cast.copy(shared.tone.value).multiplyScalar(mean * 0.07));
        wash.add(cast.copy(shared.high.value).multiplyScalar(shared.sky.value * 0.025));
      }
      shared.light.value = black ? 0.05 : towards(shared.light.value, 0.45 + 0.55 * dim, dt, 0.06);
    },
  };
}

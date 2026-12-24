// The sounds of the game itself: blades, paper, walls, fireworks, and the small ones of the other rounds.
import { BITE, type Cut, loadCuts, SLOTS } from "./cuts";
import { createStore, noise, oscillator, RATE, render, sound, svf, TAU } from "./dsp";
import { FRUIT_RECIPES, FRUIT_TAKES, type FruitEffect } from "./fruit-effects";
import { chip, clash, createDrags, type Drag, knock, puff } from "./steel";

export type Effect =
  | FruitEffect
  | Cut
  | "snip"
  | "thud"
  | "tick"
  | "swell"
  | "soft"
  | "whoosh"
  | "ring"
  | "wall"
  | "crush"
  | "chain"
  | "boom"
  | "clash"
  | "chip"
  | "puff"
  | "knock";

/** The sound of a cut laid on the beat before it is known whether the thing gets cut. */
export interface Cue {
  level(gain: number): void;
  stop(): void;
}

export interface Effects {
  /** `rate` re-pitches; `ring` and `chain` are written on C, so 2^((midi - 84) / 12) tunes them. */
  play(effect: Effect, gain?: number, delay?: number, rate?: number): void;
  /** A cut that bites at `when` on the audio clock, silent until it is given a level. */
  cue(when: number, rate: number): Cue;
  /** Keeps the sound of something rubbing going; `level` 0 stops it. */
  drag(kind: Drag, level: number, rate: number): void;
}

/** A phase that glides from one frequency to another. */
const glide = (from: number, to: number, speed: number, t: number): number =>
  TAU * (to * t + ((from - to) / speed) * (1 - Math.exp(-speed * t)));

/** Small glass above the cube: high partials that do not name a key, so nothing clashes. */
function ring(context: BaseAudioContext): AudioBuffer {
  const C = 1046.5;
  return sound(
    context,
    0.9,
    2,
    (left, right) => {
      [left, right].forEach((data, side) => {
        for (let i = 0; i < data.length; i++) {
          const t = i / RATE;
          const own = side ? 1.003 : 0.997;
          data[i] =
            (Math.sin(TAU * C * 2 * own * t) +
              0.5 * Math.sin(TAU * C * 4 * own * t) * Math.exp(-t * 6) +
              0.25 * Math.sin(TAU * C * 5.4 * own * t) * Math.exp(-t * 16)) *
            Math.min(1, t / 0.002) *
            Math.exp(-t * 6);
        }
      });
    },
    0.7,
  );
}

/** Something big going by: it swells on one side and leaves on the other. */
function wall(context: BaseAudioContext): AudioBuffer {
  return sound(context, 0.7, 2, (left, right) => {
    const white = noise(808);
    const band = svf("band", 500, 1.3);
    for (let i = 0; i < left.length; i++) {
      const k = i / left.length;
      const bulge = Math.sin(k * Math.PI);
      const value = band(white(), 300 + 1900 * bulge ** 3) * bulge ** 2;
      left[i] = value * Math.cos(k * 1.4 + 0.08);
      right[i] = value * Math.sin(k * 1.4 + 0.08);
    }
  });
}

function crush(context: BaseAudioContext): AudioBuffer {
  const dull = svf("low", 520);
  return render(
    context,
    0.34,
    (t, white) =>
      Math.tanh(2 * Math.sin(glide(190, 75, 22, t))) * Math.exp(-t * 14) +
      dull(white) * 1.6 * Math.exp(-t * 18),
    0.8,
  );
}

/** Three glass notes running up: root, fifth, octave. */
function chain(context: BaseAudioContext): AudioBuffer {
  const C = 1046.5;
  return sound(
    context,
    0.9,
    2,
    (left, right) => {
      [C, C * 1.5, C * 2].forEach((f, n) => {
        for (let i = Math.floor(n * 0.07 * RATE); i < left.length; i++) {
          const t = i / RATE - n * 0.07;
          const value =
            Math.sin(TAU * f * t + 1.4 * Math.exp(-t * 9) * Math.sin(TAU * f * 3.5 * t)) *
            Math.min(1, t / 0.002) *
            Math.exp(-t * 8);
          left[i] = left[i]! + value * (n === 2 ? 0.5 : 1 - n * 0.3);
          right[i] = right[i]! + value * (n === 0 ? 0.5 : 0.4 + n * 0.3);
        }
      });
    },
    0.75,
  );
}

/** A far firework over the snow: a soft deep burst, then its sparks, different in each ear. */
function boom(context: BaseAudioContext): AudioBuffer {
  return sound(context, 1.6, 2, (left, right) => {
    const white = noise(606);
    const dull = svf("low", 420);
    for (let i = 0; i < left.length; i++) {
      const t = i / RATE;
      left[i] = right[i] =
        Math.tanh(1.8 * Math.sin(glide(130, 46, 9, t))) * Math.exp(-t * 3.6) +
        dull(white()) * 1.4 * Math.exp(-t * 5);
    }
    [left, right].forEach((data, side) => {
      const luck = noise(607 + side);
      const spark = svf("band", 3200 + side * 400, 1.2);
      let pop = 0;
      // Clicks that thin out as they fade.
      for (let i = Math.floor(0.16 * RATE); i < data.length; i++) {
        const fade = Math.exp(-(i / RATE - 0.16) * 1.7);
        if (luck() > 1 - 0.004 * fade) pop = luck() * 3;
        pop *= 0.985;
        data[i] = data[i]! + spark(pop) * fade * 1.3;
      }
    });
  });
}

const RECIPES: Record<
  Exclude<Effect, FruitEffect | Cut | "clash">,
  (context: BaseAudioContext) => AudioBuffer
> = {
  // A blade through wool: a soft rip and a round body.
  snip: (context) => {
    const soft = svf("band", 1300, 0.6);
    return render(
      context,
      0.26,
      (t, n) =>
        soft(n) * Math.exp(-t * 24) * 1.1 +
        Math.sin(glide(330, 160, 30, t)) * Math.exp(-t * 26) * 0.55,
      0.7,
    );
  },
  thud: (context) =>
    render(
      context,
      0.26,
      (t, n) =>
        (Math.sin(TAU * 105 * t) + 0.5 * Math.sin(TAU * 196 * t) + n * 0.1) * Math.exp(-t * 20),
      0.6,
    ),
  tick: (context) =>
    render(
      context,
      0.09,
      (t) =>
        (Math.sin(TAU * 880 * t) + 0.4 * Math.sin(TAU * 2110 * t) * Math.exp(-t * 60)) *
        Math.exp(-t * 60),
      0.6,
    ),
  swell: (context) => {
    const band = svf("band", 1600, 0.8);
    return render(
      context,
      1.4,
      (t, n) => band(n, 900 + 2200 * (t / 1.4)) * (t / 1.4) ** 2 * Math.max(0, 1 - t / 1.4),
      0.25,
    );
  },
  soft: (context) =>
    render(context, 0.16, (t) => Math.sin(TAU * 440 * t) * Math.sin((t / 0.16) * Math.PI), 0.4),
  whoosh: (context) => {
    const puff = svf("low", 700);
    return render(context, 0.55, (t, n) => puff(n) * Math.sin((t / 0.55) * Math.PI) ** 2, 0.6);
  },
  ring,
  wall,
  crush,
  chain,
  boom,
  chip,
  puff,
  knock,
};

/** Takes of the clash, so that a quick exchange never repeats itself. */
const CLASHES = 3;

const isCut = (effect: Effect): effect is Cut => effect in SLOTS;
const isFruit = (effect: Effect): effect is FruitEffect => effect in FRUIT_RECIPES;

export function createEffects(context: BaseAudioContext, output: AudioNode): Effects {
  const store = createStore();
  const entry = (effect: Exclude<Effect, Cut>, take = 0) =>
    isFruit(effect)
      ? ([
          `${effect} ${take % FRUIT_TAKES}`,
          () => FRUIT_RECIPES[effect](context, take % FRUIT_TAKES),
        ] as const)
      : effect === "clash"
        ? ([`clash ${take % CLASHES}`, () => clash(context, take % CLASHES)] as const)
        : ([effect, () => RECIPES[effect](context)] as const);
  store.prefill([
    ...(Object.keys(FRUIT_RECIPES) as FruitEffect[]).flatMap((effect) =>
      Array.from({ length: FRUIT_TAKES }, (_, take) => entry(effect, take)),
    ),
    ...Array.from({ length: CLASHES }, (_, take) => entry("clash", take)),
    ...(Object.keys(RECIPES) as Array<keyof typeof RECIPES>).map((effect) => entry(effect)),
  ]);
  const cuts = loadCuts(context);
  let taken = 0;
  /** The recorded take after the last one, so that no two in a row are the same. */
  const next = (cut: Cut): AudioBuffer | null => {
    const takes = cuts[cut];
    return takes ? takes[++taken % takes.length]! : null;
  };
  return {
    drag: createDrags(context, output),
    cue(when, rate) {
      const source = context.createBufferSource();
      const level = context.createGain();
      source.buffer = next("cube");
      source.playbackRate.value = rate;
      level.gain.value = 0;
      source.connect(level).connect(output);
      source.start(Math.max(context.currentTime, when - BITE / rate));
      source.onended = () => level.disconnect();
      return {
        level: (gain) => level.gain.setTargetAtTime(gain, context.currentTime, 0.006),
        stop: () => level.gain.setTargetAtTime(0, context.currentTime, 0.015),
      };
    },
    play(effect, gain = 1, delay = 0, rate = 1) {
      const source = context.createBufferSource();
      const level = context.createGain();
      if (isCut(effect)) source.buffer = next(effect);
      else {
        const [key, make] = entry(effect, ++taken);
        source.buffer = store.get(key, make);
      }
      source.playbackRate.value = rate;
      level.gain.value = gain;
      source.connect(level).connect(output);
      source.start(context.currentTime + delay);
    },
  };
}

// Around the cutting of fruit: the air of the stroke and the hiss of a fuse. The wet hits are recorded.
import { noise, render, svf, TAU } from "./dsp";

export type FruitEffect = "cutAir" | "fuse";

/** Takes of each, so a flurry of cuts never repeats itself. */
export const FRUIT_TAKES = 3;

/** A loudness that jumps a few hundred times a second: what makes noise sound wet or crackling. */
function grains(seed: number, rate: number): (t: number) => number {
  const luck = noise(seed);
  let last = -1;
  let level = 0;
  return (t) => {
    const at = Math.floor(t * rate);
    if (at !== last) {
      last = at;
      level = Math.abs(luck()) ** 2;
    }
    return level;
  };
}

export const FRUIT_RECIPES: Record<
  FruitEffect,
  (context: BaseAudioContext, take: number) => AudioBuffer
> = {
  cutAir: (context, take) => {
    const air = svf("band", 2400, 1.4);
    return render(
      context,
      0.17,
      (t, n) =>
        air(n, 1500 + 5600 * Math.sin(Math.min(1, t / 0.1) * Math.PI)) *
        Math.min(1, t / 0.01) *
        Math.exp(-t * 26),
      0.55,
      40 + take,
    );
  },
  fuse: (context, take) => {
    const hiss = svf("high", 4200);
    const spit = grains(131 + take, 90);
    const seconds = 0.45;
    return render(
      context,
      seconds,
      (t, n) => hiss(n) * (0.35 + 2.4 * spit(t)) * Math.min(1, t * 40, (seconds - t) * 12),
      0.4,
      140 + take,
    );
  },
};

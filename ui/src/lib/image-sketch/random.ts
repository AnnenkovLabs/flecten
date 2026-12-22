export type Vec = readonly [number, number];
export type Random = () => number;

function hash(text: string): number {
  let value = 2166136261;
  for (let i = 0; i < text.length; i += 1)
    value = Math.imul(value ^ text.charCodeAt(i), 16777619) >>> 0;
  return value;
}

export function randomFrom(seed: string): Random {
  let state = hash(seed);
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export const between = (random: Random, from: number, to: number) => from + (to - from) * random();

/** Close to a normal spread, so extremes stay rare the way they do in a hand. */
export const around = (random: Random, center: number, spread: number) =>
  center + (random() + random() + random() - 1.5) * spread;

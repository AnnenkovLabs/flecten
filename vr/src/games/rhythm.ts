// Which hits of the music the hands take: the strongest ones, spread so that arms can follow.
import type { Section, Track } from "./tracks";

/** [beat within eight, from which level on it is cut]. */
export type Swing = readonly [beat: number, level: 0 | 1 | 2];

/** Swings a second at the peak and the shortest wait between two, by level. */
const PACE = [
  { rate: 1.9, wait: 0.33 },
  { rate: 3, wait: 0.23 },
  { rate: 4.3, wait: 0.165 },
] as const;
const SHARE: Record<Section, number> = {
  calm: 0.5,
  breath: 0.42,
  build: 0.75,
  peak: 1,
  finale: 1.1,
};
const STEPS = 32;

/** How much a quarter beat asks to be cut: what is heard there, and a bias for where the foot taps. */
function pull(track: Track, step: number): number {
  const heard =
    Number(track.kick[step]) + 1.1 * Number(track.snare[step]) + 0.9 * Number(track.tune[step]);
  const metre = step % 4 === 0 ? 5 : step % 2 === 0 ? 2 : 0;
  return heard > 0 ? heard + metre : 0;
}

/** The swings of the eight beats after `from`; `before` is where the last one lay in the eight before them. */
export function pickSwings(
  track: Track,
  section: Section,
  from: number,
  before = Number.NEGATIVE_INFINITY,
): Swing[] {
  const beat = 60 / track.bpm;
  const steps = Array.from({ length: STEPS }, (_, i) => ({ i, pull: pull(track, from * 4 + i) }))
    // Silence is left silent: the wait before a drop has nothing to cut.
    .filter(
      ({ i, pull }) =>
        i / 4 + 8 - before >= PACE[2].wait / beat && pull > 2 && track.loud[from + (i >> 2)]! > "1",
    )
    .sort((a, b) => b.pull - a.pull || a.i - b.i);
  const taken: Array<[number, 0 | 1 | 2]> = [];
  for (const level of [0, 1, 2] as const) {
    const { rate, wait } = PACE[level];
    const most = Math.round(rate * SHARE[section] * 8 * beat);
    const apart = (wait / beat) * 4 - 1e-6;
    for (const { i } of steps) {
      if (taken.length >= most) break;
      if (taken.every(([at]) => Math.abs(at * 4 - i) >= apart)) taken.push([i / 4, level]);
    }
  }
  return taken.sort((a, b) => a[0] - b[0]);
}

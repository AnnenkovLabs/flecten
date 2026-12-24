// A recorded track as the rounds see it: its beat, its parts and the hits the hands can follow.
import { pickSwings, type Swing } from "./rhythm";
import type { Section, Track } from "./tracks";

export type { Section } from "./tracks";
/** Beats of one part. */
export const PHRASE = 16;

export interface Song {
  track: Track;
  beat: number;
  /** The last hit comes at `last`; four beats later it has rung out. */
  last: number;
  length: number;
  sections: readonly Section[];
  /** What is worth cutting in the nth eight beats. */
  swings(nth: number): readonly Swing[];
  /** A note of the home chord, so that what sings over the track is in tune with it. */
  melody(at: number): number;
}

export function createSong(track: Track): Song {
  const beat = 60 / track.bpm;
  const { sections } = track;
  const last = sections.length * PHRASE * beat;
  const chord = [0, track.minor ? 3 : 4, 7, 12];
  const swings: Swing[][] = [];
  for (let nth = 0; nth < sections.length * 2; nth++)
    swings.push(pickSwings(track, sections[nth >> 1]!, nth * 8, swings[nth - 1]?.at(-1)?.[0]));
  return {
    track,
    beat,
    last,
    length: last + 4 * beat,
    sections,
    swings: (nth) => swings[nth] ?? [],
    melody: (at) => track.key + chord[Math.max(0, Math.floor(at / beat)) % chord.length]!,
  };
}

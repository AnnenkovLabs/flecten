// A recorded track as the rounds see it: its beat and its parts.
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
  /** A note of the home chord, so that what sings over the track is in tune with it. */
  melody(at: number): number;
}

export function createSong(track: Track): Song {
  const beat = 60 / track.bpm;
  const { sections } = track;
  const last = sections.length * PHRASE * beat;
  const chord = [0, track.minor ? 3 : 4, 7, 12];
  return {
    track,
    beat,
    last,
    length: last + 4 * beat,
    sections,
    melody: (at) => track.key + chord[Math.max(0, Math.floor(at / beat)) % chord.length]!,
  };
}

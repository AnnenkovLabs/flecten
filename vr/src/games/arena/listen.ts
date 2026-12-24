// What the arena hears in the song. Nothing else in the night reads the song.
import { PHRASE, type Section, type Song } from "../songs";

export type Part = "intro" | "verse" | "build" | "drop" | "break" | "outro";

export interface Heard {
  beat: number;
  /** 0.15 in a breath to 1 in the peak. */
  energy: number;
  /** A short swell on every kick and bass note. */
  bass: number;
  /** 0 to 1 as a build climbs into what comes next. */
  rise: number;
  /** In the peak or the finale. */
  hot: boolean;
  /** Metres per second the snow comes towards the person. */
  speed: number;
  /** True on the one frame a peak or finale begins. */
  drop: boolean;
  /** 1 on a kick, a snare or clap, a note of the tune; gone in a moment. */
  kick: number;
  snare: number;
  accent: number;
  section: Part;
  /** Seconds until the next part of another kind. */
  untilNext: number;
}

const ENERGY: Record<Section, number> = {
  calm: 0.32,
  build: 0.45,
  peak: 1,
  breath: 0.16,
  finale: 1,
};
const SPEED: Record<Section, number> = { calm: 0.3, build: 1.2, peak: 7, breath: 0.15, finale: 8 };
const PARTS: Record<Section, Part> = {
  calm: "verse",
  build: "build",
  peak: "drop",
  breath: "break",
  finale: "drop",
};
/** Digits of the track from which on a hit is worth a lamp. */
const HEARD = "5";
const loud = (s: Section): boolean => s === "peak" || s === "finale";

export function createListener(): {
  load(song: Song | undefined): void;
  read(at: number, idle: number): Heard;
} {
  const heard: Heard = {
    beat: 0,
    energy: 0.3,
    bass: 0,
    rise: 0,
    hot: false,
    speed: 0.25,
    drop: false,
    kick: 0,
    snare: 0,
    accent: 0,
    section: "intro",
    untilNext: 99,
  };
  let song: Song | undefined;
  /** The next quarter beat to be heard, and when each kind was last struck. */
  let cursor = 0;
  let kick = -9;
  let snare = -9;
  let accent = -9;
  let was = false;
  const since = (at: number, when: number, rate: number): number =>
    Math.exp(-Math.max(0, at - when) * rate);
  return {
    load(next) {
      song = next;
      cursor = 0;
      kick = snare = accent = -9;
      was = false;
    },
    /** `idle` is the running clock, for the calm breathing when no song plays. */
    read(at, idle) {
      if (!song) {
        heard.beat = idle * 1.1;
        heard.energy = 0.36;
        heard.bass = heard.rise = heard.kick = heard.snare = heard.accent = 0;
        heard.speed = 0.25;
        heard.hot = heard.drop = false;
        heard.section = "intro";
        heard.untilNext = 99;
        return heard;
      }
      const beat = at / song.beat;
      const phrase = Math.max(0, Math.min(song.sections.length - 1, Math.floor(beat / PHRASE)));
      const section = song.sections[phrase]!;
      const along = Math.max(0, Math.min(1, beat / PHRASE - phrase));
      const next = song.sections[phrase + 1];
      // A build climbs all the way; a calm part only in its last four beats before the drop.
      const climb =
        section === "build"
          ? along
          : next && loud(next) && !loud(section)
            ? Math.max(0, along * 4 - 3)
            : 0;
      const { kick: kicks, snare: snares, tune, loud: loudness } = song.track;
      for (const now = beat * 4; cursor <= now && cursor < kicks.length; cursor++) {
        const when = (cursor * song.beat) / 4;
        if (kicks[cursor]! >= HEARD) kick = when;
        if (snares[cursor]! >= HEARD) snare = when;
        if (tune[cursor]! >= HEARD) accent = when;
      }
      // Where the recording itself falls silent, so does the night.
      const full = Number(loudness[Math.max(0, Math.floor(beat))] ?? 0) / 9;
      const hot = beat >= 0 && loud(section);
      const end = song.last;
      let other = phrase + 1;
      while (other < song.sections.length && PARTS[song.sections[other]!] === PARTS[section])
        other++;
      heard.section = at >= end ? "outro" : phrase === 0 ? "intro" : PARTS[section];
      heard.untilNext = Math.max(0, Math.min(end, other * PHRASE * song.beat) - at);
      heard.beat = beat;
      heard.energy = (ENERGY[section] + 0.45 * climb) * Math.min(1, full * 1.6);
      heard.bass = since(at, kick, 6);
      heard.kick = since(at, kick, 9);
      heard.snare = since(at, snare, 7);
      heard.accent = since(at, accent, 5);
      heard.rise = climb;
      heard.speed = SPEED[section] + 3 * climb * climb;
      heard.drop = hot && !was;
      heard.hot = hot;
      was = hot;
      return heard;
    },
  };
}

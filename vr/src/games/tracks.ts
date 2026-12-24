// The recorded music: four tracks cut to the length of a round by scripts/tracks.py, and what is heard in them.
import anotherStepBack from "./tracks/another-step-back.json";
import elevate from "./tracks/elevate.json";
import furiousFreak from "./tracks/furious-freak.json";
import neonLaserHorizon from "./tracks/neon-laser-horizon.json";

export type Section = "calm" | "build" | "peak" | "breath" | "finale";

export interface Track {
  title: string;
  artist: string;
  licence: "CC0 1.0" | "CC BY 4.0";
  file: URL;
  bpm: number;
  /** One part per sixteen beats. */
  sections: readonly Section[];
  /** The home note, and whether its chord is minor. */
  key: number;
  minor: boolean;
  /** One digit per quarter beat, 9 the hardest hit. */
  kick: string;
  snare: string;
  tune: string;
  /** One digit per beat, 9 the loudest. */
  loud: string;
}

const PARTS = { c: "calm", b: "build", P: "peak", q: "breath", F: "finale" } as const;
const parts = (text: string): Section[] =>
  Array.from(text, (letter) => PARTS[letter as keyof typeof PARTS]);

export const ELEVATE: Track = {
  title: "Elevate",
  artist: "Fupi",
  licence: "CC0 1.0",
  file: new URL("./tracks/elevate.ogg", import.meta.url),
  sections: parts("ccbbPPPPPPPPqqqqbPPPF"),
  key: 69,
  minor: true,
  ...elevate,
};
export const ANOTHER_STEP_BACK: Track = {
  title: "Another Step Back",
  artist: "Of Far Different Nature",
  licence: "CC BY 4.0",
  file: new URL("./tracks/another-step-back.ogg", import.meta.url),
  sections: parts("bbPPPPPPPPPPPPqqbbPPPF"),
  key: 64,
  minor: true,
  ...anotherStepBack,
};
export const FURIOUS_FREAK: Track = {
  title: "Furious Freak",
  artist: "Kevin MacLeod",
  licence: "CC BY 4.0",
  file: new URL("./tracks/furious-freak.ogg", import.meta.url),
  sections: parts("cbPPPPqbPPPPPPPF"),
  key: 72,
  minor: true,
  ...furiousFreak,
};
export const NEON_LASER_HORIZON: Track = {
  title: "Neon Laser Horizon",
  artist: "Kevin MacLeod",
  licence: "CC BY 4.0",
  file: new URL("./tracks/neon-laser-horizon.ogg", import.meta.url),
  sections: parts("cPPPbbPPPqqqbPPPPPF"),
  key: 68,
  minor: false,
  ...neonLaserHorizon,
};

export const TRACKS = [ELEVATE, ANOTHER_STEP_BACK, FURIOUS_FREAK, NEON_LASER_HORIZON] as const;

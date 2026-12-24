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
  /** Which motif each eight beats are cut to, two for a part. */
  map: readonly string[];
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
const motifs = (text: string): string[] =>
  text.split("\n").flatMap((line) => line.trim().split(" "));

export const ELEVATE: Track = {
  title: "Elevate",
  artist: "Fupi",
  licence: "CC0 1.0",
  file: new URL("./tracks/elevate.ogg", import.meta.url),
  sections: parts("ccbbPPPPPPPPqqqqbPPPF"),
  map: motifs(`sway lantern crossing doors steps ~steps duck lean
    anthem circles ~anthem scissor mill gates pit hammer
    anthem triplet ~anthem pit scissor sweep dive ~hammer
    doors bow ~doors ripple lantern crossing ~lantern bow rise duck
    anthem rolling ~anthem pit dive ~gates mill last`),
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
  map: motifs(`climb duck steps ~climb
    anthem sweep ~anthem hammer pit gates ~mill dive
    towers rolling ~towers triplet anthem scissor pit circles
    mill ~gates ~mill dive anthem hammer ~dive ~sweep
    doors crossing ~doors bow rise steps ~rise duck
    anthem circles ~mill scissor pit hammer anthem last`),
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
  map: motifs(`echo ~echo echo ~echo
    anthem slip ~anthem ~slip pit sweep triplet hammer
    doors doors doors bow
    anthem slip ~anthem pit mill ~sweep gates hammer
    anthem rolling dive ~circles pit ~slip mill last`),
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
  map: motifs(`crossing bow
    anthem circles ~anthem mill gates pit duck ~duck climb answer
    anthem mill ~anthem scissor gates pit
    doors ripple crossing lantern ~doors bow duck rise
    anthem towers ~anthem dive sweep rolling hammer pit triplet ~towers mill last`),
  key: 68,
  minor: false,
  ...neonLaserHorizon,
};

export const TRACKS = [ELEVATE, ANOTHER_STEP_BACK, FURIOUS_FREAK, NEON_LASER_HORIZON] as const;

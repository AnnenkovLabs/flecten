// The mapping: the hand-written motifs of a song's map laid on its beats.
import { ANGLE, readMotif, type Stroke } from "./phrases";
import { PHRASE, type Song } from "./songs";

export type Level = 0 | 1 | 2;
export type WallSet = "none" | "beams" | "all";

export interface Note {
  beat: number;
  /** Seconds from the start of the song. */
  at: number;
  /** 0 left (iris), 1 right (amber). */
  hand: 0 | 1;
  col: number;
  row: number;
  angle: number;
  /** Any direction is good. */
  dot: boolean;
  /** Boxes of one stroke (a stack) share this. */
  swing: number;
  /** Part of a heavy hit: both arms at once, or several boxes in one swing. */
  accent: boolean;
}

export interface Wall {
  beat: number;
  at: number;
  /** Seconds it takes to pass. */
  length: number;
  /** The half it covers: -1 left, 1 right, 0 a beam across at brow height. */
  side: -1 | 0 | 1;
}

export interface Phrase {
  notes: Note[];
  walls: Wall[];
}

/** Metres between cells for a person of 1.75 m, and half the length of a stroke. */
export const CELL_X = 0.6;
export const CELL_Y = 0.5;
export const STROKE = 0.25;
/** Below this many beats a hand has to go back the way it came. */
export const RESET = 1.5;
export const MIN_TURN = (135 * Math.PI) / 180;
export const HAND_SPEED = 3.5;

/** Seconds a beat: a song slower than this takes the denser motifs. */
const SLOW_BEAT = 0.4;
/** Beats of one motif. */
const MOTIF = 8;
/** Beats a newcomer has between two strokes of one hand, and from one hand to the other. */
const EASY = { same: 2, other: 1 };

export const turnBetween = (a: number, b: number): number =>
  Math.abs(Math.atan2(Math.sin(a - b), Math.cos(a - b)));

type Mapped = Pick<Song, "sections" | "beat" | "track">;

/** The hardest hit within `reach` quarter beats. */
export function heard({ kick, snare, tune }: Song["track"], beats: number, reach = 0): number {
  const at = beats * 4;
  const from = Math.max(0, at - reach);
  return Math.max(
    ...[kick, snare, tune].flatMap((hits) => [...hits.slice(from, at + reach + 1)].map(Number)),
  );
}

export function createCharter(
  { sections, beat, track }: Mapped,
  round: number,
  walls: WallSet,
): (phrase: number, level: Level) => Phrase {
  const arms = [0, 1].map(() => ({ beat: -99, angle: Math.PI }));
  let swing = 0;

  /** Silence has nothing to cut; a run goes on between two hits. */
  const silent = (stroke: Stroke, beats: number, heavy: boolean): boolean =>
    heard(track, beats, heavy || stroke.beat % 1 === 0 ? 0 : 1) < 1;

  return (phrase, level) => {
    const out: Phrase = { notes: [], walls: [] };
    for (let half = 0; half < PHRASE / MOTIF; half++) {
      const start = phrase * PHRASE + half * MOTIF;
      const name = track.map[start / MOTIF]!;
      const density = level === 0 ? 0 : level - 1 + (beat > SLOW_BEAT ? 1 : 0);
      // Every second time round the whole song is played in the mirror.
      const motif = readMotif(
        round % 2 ? (name.startsWith("~") ? name.slice(1) : `~${name}`) : name,
        density,
      );

      for (const { beat: on, side } of motif.walls) {
        const beats = start + on;
        // A fast song leaves no time to step aside.
        if (walls === "none" || (side !== 0 && (walls === "beams" || beat < SLOW_BEAT))) continue;
        out.walls.push({
          beat: beats,
          at: beats * beat,
          length: side === 0 ? 0.3 * beat : beat,
          side,
        });
      }

      for (const stroke of motif.strokes) {
        const beats = start + stroke.beat;
        const both = motif.strokes.some((s) => s.beat === stroke.beat && s.hand !== stroke.hand);
        const accent = both || stroke.cells.length > 1;
        // The first four beats are for settling in.
        if (beats < 4 || silent(stroke, beats, accent)) continue;
        const arm = arms[stroke.hand]!;
        const other = arms[1 - stroke.hand]!;
        const angle = ANGLE[stroke.way];
        const wait = beats - arm.beat;
        // Where a stroke before this one was left out, the hand may not be up for it.
        if (wait < RESET && turnBetween(angle, arm.angle) < MIN_TURN - 1e-6) continue;
        // The end of a motif is left free, so that the next can open with both arms.
        if (level === 0 && (wait < EASY.same || stroke.beat > MOTIF - EASY.same)) continue;
        if (level === 0 && beats !== other.beat && beats - other.beat < EASY.other) continue;
        Object.assign(arm, { beat: beats, angle });
        swing++;
        for (const [col, row] of stroke.cells)
          out.notes.push({
            beat: beats,
            at: beats * beat,
            hand: stroke.hand,
            col,
            row,
            angle,
            // A newcomer's first phrase asks for no direction.
            dot: level === 0 && phrase === 0,
            swing,
            accent,
          });
      }
    }
    return out;
  };
}

/** The whole song at one level. */
export function chart(
  song: Mapped,
  round: number,
  level: Level = 1,
  walls: WallSet = "all",
): Phrase {
  const next = createCharter(song, round, walls);
  const all: Phrase = { notes: [], walls: [] };
  song.sections.forEach((_, phrase) => {
    const part = next(phrase, level);
    all.notes.push(...part.notes);
    all.walls.push(...part.walls);
  });
  return all;
}

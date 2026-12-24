// The mapping: figures laid on the rhythm table phrase by phrase, keeping where each blade is and goes next.
import {
  ANGLE,
  BESIDE,
  FIGURES,
  type Figure,
  LOW,
  mirrorFigure,
  mirrorStroke,
  SIGNATURES,
  type Stroke,
} from "./phrases";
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
  /** The whole figure stands a column to the left or right of the middle. */
  shift: -1 | 0 | 1;
  angle: number;
  /** Any direction is good. */
  dot: boolean;
  /** Boxes of one stroke (a tower, a slider) share this. */
  swing: number;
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

/** Nominal metres between cells, and half the length of a stroke. */
export const CELL_X = 0.42;
export const CELL_Y = 0.38;
export const STROKE = 0.25;
/** Below this many beats a hand has to go back the way it came. */
export const RESET = 1.5;
export const MIN_TURN = (135 * Math.PI) / 180;
export const HAND_SPEED = 5;

export const turnBetween = (a: number, b: number): number =>
  Math.abs(Math.atan2(Math.sin(a - b), Math.cos(a - b)));

interface Arm {
  beat: number;
  angle: number;
  x: number;
  y: number;
}

/** Rows pushed to the extremes: the same figure, bigger. */
const bigger = (stroke: Stroke): Stroke =>
  stroke.row === 1 ? { ...stroke, row: stroke.way.startsWith("U") ? 2 : 0 } : stroke;

const list = (cell: number | readonly number[]): readonly number[] =>
  typeof cell === "number" ? [cell] : cell;

/** Seconds between two cuts under which one arm at a time takes them. */
const QUICK = 0.33;
/** Beats shorter than this leave no time to step aside for a wall: the fast songs only make one duck. */
const STEP_ASIDE = 0.4;

export function createCharter(
  { sections, beat, swings: heard }: Pick<Song, "sections" | "beat" | "swings">,
  round: number,
  walls: WallSet,
): (phrase: number, level: Level) => Phrase {
  const total = sections.length * PHRASE;
  const arms: Arm[] = [0, 1].map(() => ({ beat: -99, angle: Math.PI, x: 0, y: 0 }));
  let swings = 0;
  let placed = 0;

  /** One stroke as boxes, turned and pulled in as far as the blade's last position asks. */
  const strike = (
    stroke: Stroke,
    beats: number,
    shift: -1 | 0 | 1,
    dot: boolean,
    into: Note[],
    pinned: boolean,
  ): void => {
    const arm = arms[stroke.hand]!;
    let angle = ANGLE[stroke.way];
    if (beats - arm.beat < RESET && turnBetween(angle, arm.angle) < MIN_TURN - 1e-6)
      angle = arm.angle + Math.PI;
    angle = Math.atan2(Math.sin(angle), Math.cos(angle));
    const cols = list(stroke.col);
    const rows = list(stroke.row);
    let col = cols[0]!;
    let row = rows[0]!;
    const dx = Math.sin(angle) * STROKE;
    const dy = -Math.cos(angle) * STROKE;
    const seconds = (beats - arm.beat) * beat;
    const fast = (more = 1): boolean =>
      Math.hypot((col - 1.5 + shift) * CELL_X - dx - arm.x, row * CELL_Y - dy - arm.y) >
      HAND_SPEED * more * seconds;
    // Only a single box moves; towers and sliders are designed within reach.
    if (!pinned && arm.beat > 0 && cols.length === 1 && rows.length === 1) {
      while (fast() && Math.abs(row * CELL_Y - arm.y) > CELL_Y)
        row += Math.sign(arm.y - row * CELL_Y);
      while (fast() && Math.abs((col - 1.5 + shift) * CELL_X - arm.x) > CELL_X)
        col += Math.sign(arm.x - (col - 1.5 + shift) * CELL_X);
    }
    // What no arm gets to in time is left to the music.
    if (arm.beat > 0 && fast(1.1)) return;
    const swing = ++swings;
    for (const c of cols.length > 1 ? cols : [col])
      for (const r of rows.length > 1 ? rows : [row])
        into.push({
          beat: beats,
          at: beats * beat,
          hand: stroke.hand,
          col: c,
          row: r,
          shift,
          angle,
          dot,
          swing,
        });
    const last = into[into.length - 1]!;
    arm.beat = beats;
    arm.angle = angle;
    arm.x = (last.col - 1.5 + shift) * CELL_X + dx;
    arm.y = last.row * CELL_Y + dy;
  };

  return (phrase, level) => {
    const out: Phrase = { notes: [], walls: [] };
    const section = sections[phrase]!;
    const seen = sections.slice(0, phrase).filter((s) => s === section).length;
    const pool = FIGURES[section];
    const figure = (seen === 0 && SIGNATURES[section]) || pool[(seen + round) % pool.length]!;
    const walled = section === "build" || section === "peak" || section === "finale";

    for (let half = 0; half < 2; half++) {
      const start = phrase * PHRASE + half * 8;
      // Call, then the answer in the mirror, the second time round also bigger.
      let call: Figure = half === 0 ? figure : mirrorFigure(figure);
      if (half === 1 && (seen + round) % 2 === 1)
        call = { ...call, steps: call.steps.map((step) => step.map(bigger)) };

      let wall: Wall | undefined;
      const wallBeat = start + 4;
      if (
        walls !== "none" &&
        walled &&
        ((level > 0 && beat >= STEP_ASIDE) || half === 1) &&
        wallBeat < total - 8
      ) {
        const turn = (placed + round) % 4;
        const side = beat < STEP_ASIDE ? 0 : turn === 1 ? -1 : turn === 3 ? 1 : 0;
        placed++;
        if (side === 0 || walls === "all") {
          const length = side === 0 ? 0.3 * beat : beat;
          wall = { beat: wallBeat, at: wallBeat * beat, length, side };
          out.walls.push(wall);
        }
      }

      let step = 0;
      let dodging = 0;
      let lastHand = -1;
      /** Strokes of the left hand minus those of the right in this phrase. */
      const lead = (): number =>
        new Set(out.notes.filter((n) => n.hand === 0).map((n) => n.swing)).size -
        new Set(out.notes.filter((n) => n.hand === 1).map((n) => n.swing)).size;
      let previous = -99;
      const onsets = heard(phrase * 2 + half)
        .filter(([, from]) => from <= level)
        .map(([onset]) => onset);
      for (const [i, onset] of onsets.entries()) {
        const beats = start + onset;
        // The first bar is for settling in.
        if (beats < 4) continue;
        // A breath on either side of a side wall, to step across and back.
        const from_wall = wall && wall.side !== 0 ? beats - wall.beat : 0;
        if ((from_wall > -2 && from_wall < -1) || (from_wall > 2 && from_wall < 3)) continue;
        const dodge =
          wall && beats >= wall.beat - 1 && beats <= wall.beat + (wall.side === 0 ? 1 : 2);
        if (!dodge && beats - previous < (call.stride ?? 0)) continue;
        previous = beats;
        let strokes: readonly Stroke[];
        let shift: -1 | 0 | 1 = 0;
        if (dodge) {
          const beside = wall!.side === -1 ? BESIDE : mirrorFigure(BESIDE);
          const laid = wall!.side === 0 ? LOW : beside;
          // Whichever arm has had less takes the next one.
          const ahead = lead();
          const next = laid.steps[dodging % laid.steps.length]![0]!.hand;
          if ((ahead > 0 && next === 0) || (ahead < 0 && next === 1)) dodging++;
          strokes = laid.steps[dodging++ % laid.steps.length]!;
        } else {
          strokes = call.steps[step++ % call.steps.length]!;
          if (call.sway && walls === "all") shift = onset < 4 ? -1 : 1;
        }
        // A newcomer's first phrase asks for no direction.
        const dot = level === 0 && phrase === 0;
        // In a quick run one arm at a time.
        const quick =
          Math.min(onset - (onsets[i - 1] ?? -9), (onsets[i + 1] ?? 99) - onset) * beat < QUICK;
        if (quick && strokes.length > 1)
          strokes = [strokes.find((s) => s.hand !== lastHand) ?? strokes[0]!];
        // Both arms on a downbeat with room around it, from the outer columns.
        const [only] = strokes;
        const accent = walled && !dodge && !quick && onset % 4 === 0 && level > 0;
        if (accent && strokes.length === 1 && (only!.col === 0 || only!.col === 3))
          strokes = [only!, mirrorStroke(only!)];
        lastHand = strokes.length === 1 ? strokes[0]!.hand : -1;
        // Crossed arms and the free side of a wall are laid out: nothing is pulled out of place.
        const pinned = !!dodge || (!!call.cross && strokes.length > 1);
        for (const stroke of strokes) strike(stroke, beats, shift, dot, out.notes, pinned);
      }
    }
    return out;
  };
}

/** The whole song at one level. */
export function chart(
  song: Pick<Song, "sections" | "beat" | "swings">,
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

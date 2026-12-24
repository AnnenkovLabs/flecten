import { expect, test } from "bun:test";
import {
  CELL_X,
  CELL_Y,
  chart,
  HAND_SPEED,
  type Level,
  MIN_TURN,
  type Note,
  RESET,
  STROKE,
  turnBetween,
} from "./chart";
import { FIGURES, mirrorFigure } from "./phrases";
import { createSong, PHRASE, type Song } from "./songs";
import { FURIOUS_FREAK, TRACKS } from "./tracks";

const ROUNDS = [0, 1, 2, 3, 5, 8];
const LEVELS: Level[] = [0, 1, 2];

interface Case {
  name: string;
  song: Song;
  level: Level;
  notes: Note[];
  walls: ReturnType<typeof chart>["walls"];
}

const cases: Case[] = TRACKS.map(createSong).flatMap((song) =>
  ROUNDS.flatMap((round) =>
    LEVELS.map((level) => ({
      name: `${song.track.title} r${round} l${level}`,
      song,
      level,
      ...chart(song, round, level),
    })),
  ),
);

/** The strokes of one hand: boxes of one swing together. */
const strokes = (notes: Note[], hand: number): Note[][] => {
  const out: Note[][] = [];
  for (const note of notes) {
    if (note.hand !== hand) continue;
    const last = out[out.length - 1];
    if (last && last[0]!.swing === note.swing) last.push(note);
    else out.push([note]);
  }
  return out;
};

const failures = (check: (c: Case, say: (what: string) => void) => void): string[] => {
  const out: string[] = [];
  for (const c of cases) check(c, (what) => out.length < 8 && out.push(`${c.name}: ${what}`));
  return out;
};

test("there is a rich vocabulary, mirrored", () => {
  const names = new Set(
    Object.values(FIGURES)
      .flat()
      .map((f) => f.name),
  );
  expect(names.size).toBeGreaterThanOrEqual(24);
  for (const figure of Object.values(FIGURES).flat())
    expect(mirrorFigure(mirrorFigure(figure))).toEqual(figure);
});

test("every cut lies on something heard in the track", () => {
  expect(
    failures((c, say) => {
      const { kick, snare, tune } = c.song.track;
      for (const { beat } of c.notes) {
        const heard = Math.max(...[kick, snare, tune].map((hits) => Number(hits[beat * 4])));
        if (heard < 1) say(`beat ${beat}`);
      }
    }),
  ).toEqual([]);
});

test("a peak keeps both arms busy, a breath lets them rest", () => {
  expect(
    failures((c, say) => {
      c.song.sections.forEach((section, phrase) => {
        const here = c.notes.filter((n) => Math.floor(n.beat / PHRASE) === phrase);
        const rate = new Set(here.map((n) => n.swing)).size / (PHRASE * c.song.beat);
        const [low, high] =
          section === "peak" || section === "finale" ? [1.3 + 0.55 * c.level, 6.5] : [0, 4.6];
        if (rate < low || rate > high)
          say(`phrase ${phrase} ${section} ${rate.toFixed(1)} a second`);
      });
    }),
  ).toEqual([]);
});

test("there and back: a hand that cuts again soon goes back", () => {
  expect(
    failures((c, say) => {
      for (const hand of [0, 1]) {
        const list = strokes(c.notes, hand);
        for (let i = 1; i < list.length; i++) {
          const a = list[i - 1]![0]!;
          const b = list[i]![0]!;
          if (b.beat - a.beat < RESET && turnBetween(a.angle, b.angle) < MIN_TURN - 1e-6)
            say(`hand ${hand} beat ${b.beat}`);
        }
      }
    }),
  ).toEqual([]);
});

test("the next stroke is reachable from where the last one ended", () => {
  const end = (note: Note, sign: number): [number, number] => [
    (note.col - 1.5 + note.shift) * CELL_X + sign * Math.sin(note.angle) * STROKE,
    note.row * CELL_Y - sign * Math.cos(note.angle) * STROKE,
  ];
  expect(
    failures((c, say) => {
      for (const hand of [0, 1]) {
        const list = strokes(c.notes, hand);
        for (let i = 1; i < list.length; i++) {
          const from = end(list[i - 1]!.at(-1)!, 1);
          const to = end(list[i]![0]!, -1);
          const seconds = list[i]![0]!.at - list[i - 1]![0]!.at;
          const speed = Math.hypot(to[0] - from[0], to[1] - from[1]) / seconds;
          if (speed > HAND_SPEED * 1.1 + 1e-6)
            say(`hand ${hand} beat ${list[i]![0]!.beat} ${speed.toFixed(1)}`);
        }
      }
    }),
  ).toEqual([]);
});

test("the hands never collide", () => {
  const vertical = (n: Note): boolean => Math.abs(Math.sin(n.angle)) < 1e-6;
  expect(
    failures((c, say) => {
      for (const left of c.notes) {
        if (left.hand !== 0) continue;
        for (const right of c.notes) {
          if (right.hand !== 1 || Math.abs(right.beat - left.beat) > 0.01) continue;
          const gap = right.col + right.shift - left.col - left.shift;
          const crossed = gap < 0 && Math.abs(right.row - left.row) >= 2;
          const parallel =
            vertical(left) && vertical(right) && turnBetween(left.angle, right.angle) < 0.1;
          if (!crossed && (gap < 1 || (gap < 2 && !parallel))) say(`beat ${left.beat} gap ${gap}`);
        }
      }
    }),
  ).toEqual([]);
});

test("nothing hides what comes right behind it at face height", () => {
  expect(
    failures((c, say) => {
      for (const front of c.notes) {
        const col = front.col + front.shift;
        if (front.row !== 2 || (col !== 1 && col !== 2)) continue;
        for (const back of c.notes) {
          const wait = back.beat - front.beat;
          if (wait > 0 && wait < 0.5 && back.col + back.shift === col && back.row > 0)
            say(`beat ${back.beat}`);
        }
      }
    }),
  ).toEqual([]);
});

test("the arms share each phrase, and neither goes alone for long at the peak", () => {
  expect(
    failures((c, say) => {
      c.song.sections.forEach((section, phrase) => {
        const here = c.notes.filter((n) => Math.floor(n.beat / PHRASE) === phrase);
        const left = strokes(here, 0).length;
        const right = strokes(here, 1).length;
        // The first and last phrases are cut short by the settling bar and the closing chord.
        if (phrase > 0 && phrase < c.song.sections.length - 1)
          if (Math.abs(left - right) > Math.max(2, 0.2 * (left + right)))
            say(`phrase ${phrase} ${left}/${right}`);
        if (section !== "peak") return;
        let run = 0;
        let hand = -1;
        for (const beat of new Set(here.map((n) => n.beat))) {
          const hands = new Set(here.filter((n) => n.beat === beat).map((n) => n.hand));
          if (hands.size === 2) {
            run = 0;
            continue;
          }
          const [only] = hands;
          run = only === hand ? run + 1 : 1;
          hand = only!;
          if (run > 3) say(`run at ${beat}`);
        }
      });
    }),
  ).toEqual([]);
});

test("no cut inside a wall, and the legs keep working around a beam", () => {
  let walls = 0;
  expect(
    failures((c, say) => {
      for (const wall of c.walls) {
        walls++;
        const after = wall.side === 0 ? 1 : 2;
        for (const note of c.notes) {
          if (note.beat < wall.beat - 1 || note.beat > wall.beat + after) continue;
          if (wall.side === 0 && note.row !== 0) say(`row ${note.row} under beam ${wall.beat}`);
          // The left half is columns 0 and 1.
          const col = note.col + note.shift;
          if (wall.side === -1 && col < 2) say(`col ${col} in left wall ${wall.beat}`);
          if (wall.side === 1 && col > 1) say(`col ${col} in right wall ${wall.beat}`);
        }
      }
    }),
  ).toEqual([]);
  expect(walls).toBeGreaterThan(1000);
});

test("no walls when the set is empty, beams only without room", () => {
  const slow = createSong(FURIOUS_FREAK);
  expect(chart(slow, 0, 1, "none").walls).toEqual([]);
  const beams = chart(slow, 0, 1, "beams");
  expect(beams.walls.length).toBeGreaterThan(2);
  expect(beams.walls.every((w) => w.side === 0)).toBe(true);
  expect(beams.notes.every((n) => n.shift === 0)).toBe(true);
});

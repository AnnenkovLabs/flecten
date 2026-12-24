import { expect, test } from "bun:test";
import {
  CELL_X,
  CELL_Y,
  chart,
  HAND_SPEED,
  heard,
  type Level,
  MIN_TURN,
  type Note,
  RESET,
  STROKE,
  turnBetween,
} from "./chart";
import { ANGLE, MOTIFS, readMotif } from "./phrases";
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

test("every motif begins with the hands up, leaves them up, and is named in a map", () => {
  const named = new Set(TRACKS.flatMap((track) => track.map.map((name) => name.replace("~", ""))));
  expect([...named].sort()).toEqual(Object.keys(MOTIFS).sort());
  for (const [name, versions] of Object.entries(MOTIFS))
    for (const density of versions.keys())
      for (const hand of [0, 1]) {
        const strokes = readMotif(name, density).strokes.filter((s) => s.hand === hand);
        expect(Math.cos(ANGLE[strokes[0]!.way])).toBeGreaterThan(-0.1);
        if (name !== "last") expect(Math.cos(ANGLE[strokes.at(-1)!.way])).toBeLessThan(0.1);
      }
});

test("a map covers its song", () => {
  for (const track of TRACKS) expect(track.map.length).toBe(track.sections.length * 2);
});

test("a heavy cut lies on a hit, a running one at most a quarter beat from it", () => {
  expect(
    failures((c, say) => {
      for (const { beat, accent } of c.notes)
        if (heard(c.song.track, beat, accent ? 0 : 1) < 1) say(`beat ${beat}`);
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
          section === "peak" || section === "finale" ? [1.1 + 0.65 * c.level, 6.5] : [0, 4.6];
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

/** Where a stroke through this box ends (`sign` 1) or starts (-1), in metres. */
const end = (note: Note, sign: number): [number, number] => [
  (note.col - 1.5) * CELL_X + sign * Math.sin(note.angle) * STROKE,
  note.row * CELL_Y - sign * Math.cos(note.angle) * STROKE,
];

test("the next stroke is reachable from where the last one ended", () => {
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
          const gap = right.col - left.col;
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
        const { col } = front;
        if (front.row !== 2 || (col !== 1 && col !== 2)) continue;
        for (const back of c.notes) {
          const wait = back.beat - front.beat;
          if (wait > 0 && wait < 0.5 && back.col === col && back.row > 0) say(`beat ${back.beat}`);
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
          if (Math.abs(left - right) > Math.max(c.level ? 2 : 3, 0.2 * (left + right)))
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

test("row 2 is an accent, and there is one: 8 to 14 percent of the cubes", () => {
  for (const level of [1, 2]) {
    const notes = cases.filter((c) => c.level === level).flatMap((c) => c.notes);
    const share = notes.filter((n) => n.row === 2).length / notes.length;
    expect(share).toBeGreaterThanOrEqual(0.08);
    expect(share).toBeLessThanOrEqual(0.14);
  }
});

test("the first beat of each peak takes both arms straight down", () => {
  expect(
    failures((c, say) => {
      c.song.sections.forEach((section, phrase) => {
        if (section !== "peak" || c.song.sections[phrase - 1] === "peak") return;
        const first = c.notes.filter((n) => n.beat === phrase * PHRASE);
        if (new Set(first.map((n) => n.hand)).size < 2) say(`phrase ${phrase}`);
        if (first.some((n) => n.angle !== 0)) say(`phrase ${phrase} not down`);
      });
    }),
  ).toEqual([]);
});

test("a hand moves 0.55 to 0.8 m on average to its next stroke", () => {
  for (const level of [1, 2]) {
    let travel = 0;
    let moves = 0;
    for (const c of cases.filter((c) => c.level === level))
      for (const hand of [0, 1]) {
        const list = strokes(c.notes, hand);
        for (let i = 1; i < list.length; i++) {
          const from = end(list[i - 1]!.at(-1)!, 1);
          const to = end(list[i]![0]!, -1);
          travel += Math.hypot(to[0] - from[0], to[1] - from[1]);
          moves++;
        }
      }
    expect(travel / moves).toBeGreaterThanOrEqual(0.55);
    expect(travel / moves).toBeLessThanOrEqual(0.8);
  }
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
          const { col } = note;
          if (wall.side === -1 && col < 2) say(`col ${col} in left wall ${wall.beat}`);
          if (wall.side === 1 && col > 1) say(`col ${col} in right wall ${wall.beat}`);
        }
      }
    }),
  ).toEqual([]);
  expect(walls).toBeGreaterThan(TRACKS.length * ROUNDS.length * LEVELS.length * 5);
});

test("no walls when the set is empty, beams only without room", () => {
  const slow = createSong(FURIOUS_FREAK);
  expect(chart(slow, 0, 1, "none").walls).toEqual([]);
  const beams = chart(slow, 0, 1, "beams");
  expect(beams.walls.length).toBeGreaterThan(2);
  expect(beams.walls.every((w) => w.side === 0)).toBe(true);
});

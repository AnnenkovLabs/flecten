// What comes down the track in the squat round: a unit of eight beats for every squat, on the music.
export interface Item {
  /** Beats from the start of the song at which it reaches the person. */
  beat: number;
  /** Beats it takes to pass; only walls. */
  length: number;
  kind: "beam" | "step" | "bell";
  /** -1 left, 1 right; a beam is across. */
  side: -1 | 0 | 1;
}

const UNITS = [
  "one",
  "one",
  "double",
  "one",
  "long",
  "step",
  "one",
  "double",
  "long",
  "step",
] as const;
const FIRST = 8;
const EVERY = 8;

/** Seated people get bells alone: both arms up counts, then one side and the other. */
export function squatChart(beats: number, seated: boolean, steps: boolean): Item[] {
  const items: Item[] = [];
  const add = (beat: number, kind: Item["kind"], side: Item["side"] = 0, length = 0.5): void => {
    if (beat < beats) items.push({ beat, kind, side, length });
  };
  const pair = (beat: number): void => {
    add(beat, "bell", -1);
    add(beat, "bell", 1);
  };
  for (let i = 0, beat = FIRST; beat < beats; i++) {
    const long = UNITS[i % UNITS.length] === "long";
    const way = i % 4 < 2 ? -1 : 1;
    if (seated) {
      pair(beat);
      add(beat + 4, "bell", way);
      add(beat + 5.5, "bell", way === 1 ? -1 : 1);
      // No walls to wait for: a little more air between two raises.
      beat += EVERY + 2;
      continue;
    }
    const unit = UNITS[i % UNITS.length]!;
    add(beat, "beam", 0, unit === "long" ? 2 : unit === "double" ? 0.3 : 0.5);
    if (unit === "double") add(beat + 2, "beam", 0, 0.3);
    if (unit === "step" && steps) {
      add(beat + 3, "step", way, 1);
      add(beat + 5.5, "bell", way === 1 ? -1 : 1);
    } else if (i % 2) {
      add(beat + 4, "bell", way);
      add(beat + 5, "bell", way === 1 ? -1 : 1);
    } else pair(beat + (unit === "one" ? 4 : 6));
    // A held one is given its two beats back.
    beat += long ? EVERY + 2 : EVERY;
  }
  return items;
}

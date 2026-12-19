import { z } from "zod";

/** The character of the work. How much the model thinks stays with the reasoning level. */
export const DIFFICULTIES = [
  "standard",
  "cardinal",
  "flash",
  "ux-overthink",
  "crash-test",
  "persistent",
] as const;
export const DifficultySchema = z.enum(DIFFICULTIES);
export type Difficulty = z.infer<typeof DifficultySchema>;

/** Product names, the same in every language. */
export const DIFFICULTY_NAMES: Record<Difficulty, string> = {
  standard: "Standard",
  cardinal: "Cardinal",
  flash: "Flash",
  "ux-overthink": "UX Overthink",
  "crash-test": "Crash Test",
  persistent: "Persistent",
};

interface JournalEvent {
  type: string;
  difficulty?: Difficulty | undefined;
  event?: object | undefined;
}

/** The chat's current mode. A resumed Worker can start without a new parent run, so both count. */
export function lastDifficulty(events: readonly JournalEvent[]): Difficulty {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    const source = event?.type === "worker.event" ? (event.event as JournalEvent) : event;
    if (source?.type === "session.started" && source.difficulty) return source.difficulty;
  }
  return "standard";
}

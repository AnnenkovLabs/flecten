import cardinal from "../../prompts/difficulty/cardinal.md" with { type: "text" };
import crashTest from "../../prompts/difficulty/crash-test.md" with { type: "text" };
import flash from "../../prompts/difficulty/flash.md" with { type: "text" };
import frame from "../../prompts/difficulty/frame.md" with { type: "text" };
import persistent from "../../prompts/difficulty/persistent.md" with { type: "text" };
import standard from "../../prompts/difficulty/standard.md" with { type: "text" };
import talker from "../../prompts/difficulty/talker.md" with { type: "text" };
import twin from "../../prompts/difficulty/twin.md" with { type: "text" };
import uxOverthink from "../../prompts/difficulty/ux-overthink.md" with { type: "text" };
import { DIFFICULTY_NAMES, type Difficulty } from "../../shared/difficulty";
import type { Message } from "./types";

const MODES: Record<Exclude<Difficulty, "standard">, string> = {
  cardinal,
  flash,
  "ux-overthink": uxOverthink,
  "crash-test": crashTest,
  persistent,
};

export interface DeliveredDifficulty {
  difficulty: Difficulty;
  /** Text the model has not seen yet; absent when the history already carries the mode. */
  note?: string;
}

function noteFor(difficulty: Difficulty, role: "talker" | "worker" | undefined): string {
  if (difficulty === "standard") return standard.trim();
  if (role === "talker") return talker.trim().replaceAll("{{mode}}", DIFFICULTY_NAMES[difficulty]);
  return `${MODES[difficulty].trim()}\n\n${frame.trim()}`;
}

/** What Twin should expect from the mode; nothing for the usual way of working. */
export function difficultyForTwin(difficulty: Difficulty): string | undefined {
  if (difficulty === "standard") return undefined;
  return twin
    .trim()
    .replace("{{mode}}", DIFFICULTY_NAMES[difficulty])
    .replace("{{instructions}}", () => MODES[difficulty].trim());
}

/** The history itself remembers the mode, so restarts and branch switches need no extra state. */
function activeDifficulty(history: readonly Message[]): Difficulty | undefined {
  const message = history.findLast((entry) => entry.role === "user" && entry.difficulty);
  return message?.role === "user" ? message.difficulty : undefined;
}

/** The mode of the next run. A run that names none keeps the one already in force. */
export function deliverDifficulty(
  requested: Difficulty | undefined,
  history: readonly Message[],
  role?: "talker" | "worker",
): DeliveredDifficulty | undefined {
  const active = activeDifficulty(history);
  const difficulty = requested ?? active;
  if (difficulty === undefined || difficulty === (active ?? "standard"))
    return active && { difficulty: active };
  return { difficulty, note: noteFor(difficulty, role) };
}

/** Compaction drops the delivered text. A switched-off mode is restated too: the kept request may quote it. */
export function restateDifficulty(
  history: readonly Message[],
  role?: "talker" | "worker",
): Required<DeliveredDifficulty> | undefined {
  const difficulty = activeDifficulty(history);
  return difficulty && { difficulty, note: noteFor(difficulty, role) };
}

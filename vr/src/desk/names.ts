import type { ActiveAccessMode } from "../../../shared/access-mode";
import type { Difficulty } from "../../../shared/difficulty";
import type { Level } from "../client/types";
import { language, type MessageKey, t } from "../text";

/** The words of the desktop app for levels, access and modes. */
const LEVELS: Record<Level, MessageKey> = {
  auto: "Auto",
  none: "none",
  minimal: "minimal",
  low: "low",
  medium: "medium",
  high: "high",
  xhigh: "very high",
  max: "maximum",
};

export function levelName(level: Level): string {
  const name = t(LEVELS[level]);
  return name.charAt(0).toLocaleUpperCase(language()) + name.slice(1);
}

const ACCESS: Record<ActiveAccessMode, [name: MessageKey, hint: MessageKey]> = {
  agent: [
    "Agent",
    "Reads, edits and runs commands in the project. Asks before accessing another folder or destructive actions.",
  ],
  confirm: ["Confirm changes", "Reads freely. Asks before changes, commands and connected tools."],
  full: [
    "Full access",
    "Works across your computer without routine approvals. Process isolation is off.",
  ],
  custom: ["Custom access", "Advanced settings differ from these modes."],
};

export const accessName = (mode: ActiveAccessMode): string => t(ACCESS[mode][0]);
export const accessHint = (mode: ActiveAccessMode): string => t(ACCESS[mode][1]);

const DIFFICULTY: Record<Difficulty, MessageKey> = {
  standard: "The usual way of working",
  cardinal: "Digs down to the real cause and fixes it there",
  flash: "Shortest path to a correct result, no extra steps",
  "ux-overthink": "Adds its own small touches that make the result feel polished",
  "crash-test": "Builds it, then tries hard to break it and fixes what fails",
  persistent: "Keeps going while the result can still get noticeably better",
};

export const difficultyHint = (difficulty: Difficulty): string => t(DIFFICULTY[difficulty]);

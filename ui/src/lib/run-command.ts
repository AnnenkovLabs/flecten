import type { Difficulty } from "../../../shared/difficulty";
import type { LinesMessageOrigin } from "../../../shared/lines";
import type { ContextReference } from "./composer/context-types";
import type { ReasoningEffort } from "./types";

/** Ends or starts plan mode of one chat. */
export type PlanCommand = { type: "plan.set"; sessionId: string; active: boolean };

/** The `run` command the UI sends to start or continue a turn. */
export type RunCommand = {
  type: "run";
  origin?: LinesMessageOrigin;
  prompt: string;
  reasoning?: ReasoningEffort;
  /** Share of the characters that came from voice input, 0 to 100. */
  voiceShare?: number;
  difficulty?: Difficulty;
  sessionId?: string;
  attachments?: string[];
  contexts?: ContextReference[];
  inlineImages?: import("../../../shared/inline-images").InlineImage[];
  /** Id of this send; the same id twice starts one run. */
  clientId?: string;
  resumed?: boolean;
  continuation?: boolean;
  internal?: boolean;
  /** Sent from a chat beside the main one: the core's focus stays where it is. */
  background?: boolean;
};

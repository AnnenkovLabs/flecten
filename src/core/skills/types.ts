import type { SkillReference } from "../../../shared/skills";
import type { Message } from "../types";

export interface SkillDelivery {
  text: string;
  references: SkillReference[];
}

/** Core asks for ready skills at a step boundary and never waits for a selection in progress. */
export interface SkillSessionPort {
  beforeTurn(
    sessionId: string,
    history: readonly Message[],
    maxTokens: number,
  ): Promise<SkillDelivery | undefined>;
}

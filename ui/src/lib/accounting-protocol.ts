import type { AgentBudget } from "./agent-types";

export type AccountingEvent =
  | { type: "budget"; sessionId: string; budget: AgentBudget }
  | { type: "task.budget"; sessionId: string; budget: AgentBudget }
  | {
      type: "usage.unavailable";
      sessionId: string;
      purpose?: "translation" | "vision" | "compaction" | "small_tasks" | "progress";
      provider?: string;
      model?: string;
    };

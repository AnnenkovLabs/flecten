import type { TwinDecision, TwinDelegateInput } from "../../shared/twin";
import type { TwinActivity } from "../../shared/twin-activity";
import { RepetitionLoopError } from "../core/loop/repetition";
import type { Command } from "../core/types";
import { TwinInferenceError } from "../twin/inference-error";

type TwinDelegatePhase = TwinDelegateInput["phase"];

export const PASSIVE_CHECKPOINT_TOOLS = new Set([
  "read",
  "glob",
  "grep",
  "lsp",
  "todo",
  "memory",
  "skill",
  "web_search",
  "web_fetch",
]);

export function isRepetitionError(error: unknown): boolean {
  if (error instanceof RepetitionLoopError) return true;
  if (error instanceof TwinInferenceError && error.cause instanceof RepetitionLoopError) {
    return true;
  }
  return false;
}

export function twinMessageText(decision: TwinDecision): string {
  const voice = decision.voice.trim();
  const instructions = decision.instructions.trim();
  if (!instructions || voice.includes(instructions)) return voice;
  return `${voice}\n\n${instructions}`;
}

export function finalSummaryText(summary: string, lastAssistant: string): string {
  const primary = summary.trim();
  const fallback = lastAssistant.trim();
  if (!primary) return fallback;
  if (!fallback || primary === fallback || primary.includes(fallback)) return primary;
  if (fallback.includes(primary)) return fallback;
  return `${primary}\n\n${fallback}`;
}

export function twinActivity(
  phase: TwinDelegatePhase,
  state: TwinActivity["state"],
  corrections: number,
  extra: Partial<Omit<TwinActivity, "phase" | "state" | "corrections">> = {},
): TwinActivity {
  return {
    phase,
    state,
    emotion: "calm",
    voice: "",
    instructions: "",
    entryIds: [],
    corrections,
    provider: "",
    model: "",
    ...extra,
  };
}

export async function dispatchTwinBargeIn(
  decision: TwinDecision,
  phase: TwinDelegatePhase,
  target: "main" | "worker",
  channels: {
    sessionId: () => string;
    sendToChat: (command: Command) => Promise<unknown>;
    sendToWorker?: (command: Command) => Promise<unknown>;
  },
): Promise<void> {
  const text = twinMessageText(decision);
  if (!text) return;
  if (phase !== "final") {
    const send =
      target === "worker" && channels.sendToWorker ? channels.sendToWorker : channels.sendToChat;
    await send({ type: "queue.add", text, mode: "steer", actor: "twin" });
    return;
  }
  const sessionId = channels.sessionId();
  await channels.sendToChat({
    type: "run",
    ...(sessionId ? { sessionId } : {}),
    prompt: text,
    actor: "twin",
  });
}

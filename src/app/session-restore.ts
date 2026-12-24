import type { HarnessConfig } from "../config/schema";
import type { PromptSection } from "../core/prompt";
import type { SessionOptions } from "../core/session/options";
import { phaseFromEvent } from "../core/session/state";
import type { LinesRuntime } from "../lines/runtime";
import { readSession } from "../store/events/read";
import { restoredQueue } from "../store/queue";
import { createConversation } from "./conversation";
import { conversationBudget } from "./conversation-budget";
import { conversationOptions } from "./conversation-options";
import type { PromptStability } from "./prompt-stability";
import type { sessionModels } from "./session-models";
import type { SessionStorage } from "./session-storage";
import type { TwinRuntime } from "./session-twin";
import { createSingleSession } from "./single-session";

/** Old logs and current logs yield the same core-owned phase after a restart. */
export async function restoredSession(
  cwd: string,
  sessionId: string | undefined,
  storage?: { read(id: string): Promise<import("../core/types").Event[]> },
) {
  if (!sessionId) return {};
  const [events, queue] = await Promise.all([
    storage ? storage.read(sessionId) : readSession(cwd, sessionId),
    restoredQueue(cwd, sessionId),
  ]);
  let phase: import("../../shared/session-state").SessionPhase = "idle";
  let interrupted = false;
  for (const event of events) {
    phase = phaseFromEvent(event, phase);
    if (event.type === "run.interrupted") interrupted = true;
    else if (event.type === "session.started") interrupted = false;
  }
  // A restored handle has no active controller, even if the last process died mid-stream.
  if (phase === "running" || phase === "writing") {
    phase = "stopped";
    interrupted = true;
  }
  return { sessionId, initialPhase: phase, interrupted, ...(queue ? { queue } : {}) };
}

export async function openSession(
  id: string | undefined,
  app: {
    lines: LinesRuntime | undefined;
    logs: SessionStorage;
    models: ReturnType<typeof sessionModels>;
    sessionOptions: (id?: string) => SessionOptions;
    twin: TwinRuntime;
    projectRoot: string | null;
    promptStability: PromptStability;
    config: () => HarnessConfig;
    sections: () => readonly PromptSection[];
    repoMap: () => boolean;
  },
) {
  const { logs, models, twin } = app;
  const line = app.lines?.bySession(id);
  const sessionId = line?.book.sessionId ?? id;
  if (sessionId) await models.load(sessionId);
  const base = app.sessionOptions(sessionId);
  const options = { ...base, ...(await restoredSession(base.cwd, sessionId, logs)) };
  const events = sessionId ? await logs.read(sessionId) : [];
  if (line)
    return line.voice.session(
      { ...options, taskBudget: conversationBudget(options, events) },
      events,
    );
  if (!models.conversation(app.config(), sessionId))
    return createSingleSession({ ...options, twin }, events);
  return createConversation(options, {
    events,
    twin,
    configure: (current, execute) =>
      conversationOptions(
        current,
        app.config(),
        app.sections(),
        execute,
        app.projectRoot,
        models.choice(current.sessionId ?? sessionId),
        app.promptStability,
        app.repoMap() ? undefined : false,
      ),
  });
}

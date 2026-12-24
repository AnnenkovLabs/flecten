import type { HarnessConfig } from "../config/schema";
import type { PromptSection } from "../core/prompt";
import type { SessionOptions } from "../core/session/options";
import type { SessionHandle } from "../core/session/session";
import { phaseFromEvent } from "../core/session/state";
import type { LinesRuntime } from "../lines/runtime";
import { assertStays } from "../move/mark";
import { movedSection } from "../move/prompt";
import { restorePlanHold } from "../security/holds";
import { readSession } from "../store/events/read";
import { restoredQueue } from "../store/queue";
import { createConversation } from "./conversation";
import { conversationBudget } from "./conversation-budget";
import { conversationOptions } from "./conversation-options";
import type { PromptStability } from "./prompt-stability";
import { chatSandboxScope } from "./sandbox-session";
import { systemPrompt } from "./session-config";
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

/** Commands that start a turn or change the chat; refused once its live copy is elsewhere. */
const TURNS: ReadonlySet<string> = new Set([
  "run",
  "queue.add",
  "queue.edit",
  "queue.remove",
  "queue.send",
  "checkpoint.restore",
  "context.compact",
]);

/** The mark is read from disk at every turn, so it holds across restarts and open handles. */
function staysHere<T extends Pick<SessionHandle, "send">>(cwd: string, id: string, handle: T): T {
  const send = handle.send.bind(handle);
  handle.send = async (command) => {
    if (TURNS.has(command.type)) await assertStays(cwd, id);
    return send(command);
  };
  return handle;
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
  const events = sessionId ? await logs.read(sessionId) : [];
  const options = {
    ...base,
    ...(await restoredSession(base.cwd, sessionId, { read: async () => events })),
  };
  if (sessionId) restorePlanHold(sessionId, events);
  if (line)
    return line.voice.session(
      { ...options, taskBudget: conversationBudget(options, events) },
      events,
    );
  const guard = <T extends Pick<SessionHandle, "send">>(handle: T) =>
    sessionId ? staysHere(options.cwd, sessionId, handle) : handle;
  const moved = async (folder: string) => {
    const section = sessionId && (await movedSection(options.cwd, sessionId, folder));
    return section ? [...app.sections(), section] : app.sections();
  };
  if (!models.conversation(app.config(), sessionId)) {
    const scope = await chatSandboxScope(options, app.config());
    const folder = scope?.cwd ?? options.cwd;
    const arrived = (await moved(folder)).some((section) => section.id === "chat-moved");
    if (!scope && !arrived) return guard(createSingleSession({ ...options, twin }, events));
    const buildPrompt = async (tools: SessionOptions["tools"]) =>
      app.promptStability.fields(
        await systemPrompt(
          folder,
          models.config(app.config(), sessionId),
          await moved(folder),
          tools,
          undefined,
          app.projectRoot,
          { git: false, ...(app.repoMap() ? {} : { repoMap: false }) },
        ),
      );
    let prompt = await buildPrompt(options.tools);
    let projectPrompt = options.system;
    let tools = options.tools;
    let configuring = Promise.resolve();
    const session = createSingleSession({ ...options, ...scope, ...prompt, twin }, events);
    return guard({
      ...session,
      update(next: Partial<SessionOptions>) {
        configuring = configuring
          .catch(() => undefined)
          .then(async () => {
            const current = await chatSandboxScope(options, app.config());
            tools = next.tools ?? tools;
            if (next.system !== undefined && next.system !== projectPrompt) {
              prompt = await buildPrompt(tools);
              projectPrompt = next.system;
            }
            session.update({ ...next, ...(current ?? scope), ...prompt });
          });
        void configuring.catch(() => undefined);
      },
      async send(command: Parameters<typeof session.send>[0]) {
        if (command.type === "run" || command.type === "queue.add") await configuring;
        return session.send(command);
      },
    });
  }
  const conversation = await createConversation(options, {
    events,
    twin,
    configure: async (current, execute) =>
      conversationOptions(
        current,
        app.config(),
        await moved((await chatSandboxScope(current, app.config()))?.cwd ?? options.cwd),
        execute,
        app.projectRoot,
        models.choice(current.sessionId ?? sessionId),
        app.promptStability,
        app.repoMap() ? undefined : false,
      ),
  });
  return guard(conversation);
}

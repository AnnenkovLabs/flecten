import { z } from "zod";
import { type AccessMode, AccessModeSchema } from "../../../shared/access-mode";
import { type Difficulty, DifficultySchema } from "../../../shared/difficulty";
import { type ModelChoice, ModelChoiceSchema } from "../../../shared/model-choice";
import {
  levelOf,
  levelsOf,
  listModels,
  modelLabel,
  type Picked,
  pickLevel,
  switchModel,
} from "../../../ui/src/lib/models/choice";
import { SetupEvent, SetupInfo, Started } from "./events";
import type { Level, ModelGroup, Setup, VrAgent } from "./types";

const StatusReply = z.looseObject({ info: SetupInfo, state: z.unknown() });
const ModelReply = z.looseObject({ info: ModelChoiceSchema.loose() });
const AccessReply = z.looseObject({
  info: z.looseObject({ accessMode: z.enum([...AccessModeSchema.options, "custom"]) }),
});
const CompactReply = z.looseObject({
  compacted: z.boolean().optional(),
  scheduled: z.boolean().optional(),
});

function same(a: Setup | undefined, b: Setup | undefined): boolean {
  if (!a || !b) return a === b;
  return (
    a.provider === b.provider &&
    a.model === b.model &&
    a.modelName === b.modelName &&
    a.level === b.level &&
    a.levels.length === b.levels.length &&
    a.levels.every((level, index) => level === b.levels[index]) &&
    a.difficulty === b.difficulty &&
    a.access === b.access &&
    a.context === b.context &&
    a.trust === b.trust
  );
}

export function createSetup(
  command: VrAgent["command"],
  current: () => { id: string; signal: AbortSignal; workspaceSignal: AbortSignal },
  memory: Pick<Storage, "getItem" | "setItem"> | undefined,
  emit: () => void,
) {
  type Info = z.infer<typeof SetupInfo>;
  let workspace: Info | undefined;
  let choice: ModelChoice | undefined;
  const modes = new Map<string, Difficulty>();
  let difficulty: Difficulty = "standard";
  let context: number | undefined;
  let trustRejected = false;
  let opening = false;
  let published: Setup | undefined;
  let publishedModels = "";
  let groups: ModelGroup[] = [];
  const statusListeners = new Set<(info: Info) => void>();
  let modelQueue = Promise.resolve();
  let modelInFlight: string | undefined;

  const providerModels = (id: string) =>
    workspace?.providers.find((p) => p.id === id)?.models ?? {};

  function setup(): Setup | undefined {
    if (!workspace) return undefined;
    const { provider, model, reasoning } = choice ?? workspace;
    const models = providerModels(provider);
    const { auto, levels } = levelsOf(models, model);
    return {
      provider,
      model,
      modelName: modelLabel(models, model).name,
      level: levelOf(models, model, reasoning ?? "auto"),
      levels: levels.length && auto ? ["auto", ...levels] : levels,
      difficulty,
      access: workspace.accessMode,
      context,
      trust:
        !trustRejected && workspace.trustRequired && !workspace.trustAccepted
          ? (workspace.projectRoot ?? workspace.cwd)
          : undefined,
    };
  }

  function notify(force = false): void {
    if (opening) return;
    const next = setup();
    const models = JSON.stringify(groups);
    if (!force && same(next, published) && models === publishedModels) return;
    published = next;
    publishedModels = models;
    emit();
  }

  function updateWorkspace(info: Info): void {
    workspace = info;
    groups = info.providers.flatMap(({ id, name, models }) => {
      const entries = listModels(models).map(({ id, name }) => ({ id, name }));
      return entries.length ? [{ provider: id, name, models: entries }] : [];
    });
  }

  function setDifficulty(value: Difficulty): void {
    difficulty = value;
    const { id } = current();
    modes.set(id, value);
    memory?.setItem(`vr.mode.${id}`, value);
    notify();
  }

  function event(raw: unknown): void {
    const parsed = SetupEvent.safeParse(raw);
    if (!parsed.success) return;
    const one = parsed.data;
    if (one.type === "status") {
      updateWorkspace(one);
      for (const listener of statusListeners) listener(one);
    } else {
      if (one.sessionId !== current().id) return;
      if (one.type === "model.selected") {
        if (modelInFlight === one.sessionId) return;
        choice = one;
      } else if (one.type === "context.usage") {
        context = Math.min(1, Math.max(0, one.used / one.window));
      } else {
        const started = one.type === "worker.event" ? Started.safeParse(one.event).data : one;
        if (started?.difficulty) setDifficulty(started.difficulty);
        return;
      }
    }
    notify();
  }

  // Unscoped status acknowledges the command before returning its data in a status event.
  async function readDefault(signal: AbortSignal): Promise<Info> {
    const timeout = AbortSignal.any([signal, AbortSignal.timeout(30000)]);
    timeout.throwIfAborted();
    const { promise, resolve, reject } = Promise.withResolvers<Info>();
    const abort = () => reject(timeout.reason);
    statusListeners.add(resolve);
    timeout.addEventListener("abort", abort, { once: true });
    try {
      const [, info] = await Promise.all([command("status", {}, timeout), promise]);
      return info;
    } finally {
      statusListeners.delete(resolve);
      timeout.removeEventListener("abort", abort);
    }
  }

  async function restore(): Promise<unknown> {
    const { id, signal } = current();
    const previous = choice;
    let answer: unknown;
    try {
      answer = await command("status", { sessionId: id }, signal);
    } catch {
      const info = await readDefault(signal);
      if (!signal.aborted && choice === previous) choice = info;
      notify();
      return;
    }
    const parsed = StatusReply.safeParse(answer);
    if (!parsed.success || signal.aborted) return;
    const { info, state } = parsed.data;
    updateWorkspace(info);
    if (choice === previous) choice = info;
    notify();
    return state;
  }

  function select(
    pick: (selected: ModelChoice) => Picked & { provider: string; variant?: string },
  ): Promise<void> {
    const { id, signal, workspaceSignal } = current();
    const pending = modelQueue.then(async () => {
      signal.throwIfAborted();
      const selected = choice ?? workspace;
      if (!selected) throw new Error("Chat status is unavailable");
      const { provider, model, reasoning, variant } = pick(selected);
      modelInFlight = id;
      try {
        const answer = ModelReply.safeParse(
          await command("model.set", {
            sessionId: id,
            provider,
            model,
            ...(reasoning === "auto" ? {} : { reasoning }),
            ...(variant === undefined ? {} : { variant }),
          }),
        );
        if (!workspaceSignal.aborted && current().id === id && answer.success) {
          choice = answer.data.info;
          notify();
        }
      } finally {
        modelInFlight = undefined;
      }
    });
    modelQueue = pending.catch(() => {});
    return pending;
  }

  return {
    event,
    restore,
    resetWorkspace() {
      opening = true;
      workspace = undefined;
      groups = [];
      trustRejected = false;
    },
    focus(id: string, fresh: boolean) {
      opening = true;
      choice = undefined;
      context = undefined;
      const stored = DifficultySchema.safeParse(memory?.getItem(`vr.mode.${id}`));
      difficulty = fresh ? "standard" : (modes.get(id) ?? stored.data ?? "standard");
    },
    opened() {
      opening = false;
      notify(true);
    },
    setup,
    models: () => groups,
    difficulty: () => difficulty,
    setDifficulty,
    setModel(provider: string, model: string) {
      return select((selected) => ({
        ...switchModel(
          providerModels(provider),
          model,
          levelOf(providerModels(selected.provider), selected.model, selected.reasoning ?? "auto"),
        ),
        provider,
      }));
    },
    setLevel(level: Level) {
      return select(({ provider, model, variant }) => ({
        ...pickLevel(providerModels(provider), model, level),
        provider,
        variant,
      }));
    },
    async setAccess(mode: AccessMode) {
      const { workspaceSignal } = current();
      const answer = AccessReply.safeParse(await command("access.set", { mode }));
      if (workspaceSignal.aborted || !workspace || !answer.success) return;
      workspace = { ...workspace, accessMode: answer.data.info.accessMode };
      notify();
    },
    async compact() {
      const { id } = current();
      const reply = CompactReply.safeParse(await command("context.compact", { sessionId: id }));
      return reply.success && (reply.data.compacted === true || reply.data.scheduled === true);
    },
    async trust(accept: boolean) {
      const { workspaceSignal } = current();
      await command(accept ? "trust.accept" : "trust.reject");
      if (workspaceSignal.aborted) return;
      trustRejected = !accept;
      try {
        await readDefault(workspaceSignal);
      } finally {
        if (!workspaceSignal.aborted) notify();
      }
    },
  };
}

import commandExplanationPrompt from "../../prompts/command-explanation.md" with { type: "text" };
import sessionTitlePrompt from "../../prompts/session-title.md" with { type: "text" };
import type { HarnessConfig } from "../config/schema";
import type { Event, LeafSessionEvent, Usage } from "../core/types";
import { createProvider } from "../providers/registry";
import { isObject } from "../util/json";
import { maxOutputTokens } from "./provider-state";
import type { SessionStorage } from "./session-storage";
import { buildTitleInput, collectTitleContext, isUserPromptStart } from "./title-context";

const SMALL_TASK_TIMEOUT_MS = 15_000;
const EXPLANATION_CACHE_LIMIT = 256;
const EXPLAINED_CALLS_LIMIT = 512;
const SESSION_CACHE_LIMIT = 128;
const REGENERATE_TITLE_PROMPT_COUNT = 5;

function setBoundedMap<K, V>(map: Map<K, V>, key: K, value: V, limit: number): void {
  map.delete(key);
  map.set(key, value);
  while (map.size > limit) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
}

function addBoundedSet<K>(set: Set<K>, key: K, limit: number): void {
  set.delete(key);
  set.add(key);
  while (set.size > limit) {
    const oldest = set.values().next().value;
    if (oldest === undefined) break;
    set.delete(oldest);
  }
}

export interface SmallTasksTarget {
  provider: string;
  model: string;
  reasoning: HarnessConfig["reasoning"];
  variant?: string;
}

export function smallTasksTarget(config: HarnessConfig): SmallTasksTarget | undefined {
  const modelId = config.smallTasks?.model?.trim();
  if (!modelId) return undefined;
  const providerId = config.smallTasks?.provider?.trim() || config.provider;
  const provider = config.providers[providerId];
  if (!provider) return undefined;
  const model = provider.models[modelId];
  if (Object.keys(provider.models).length > 0 && !model) return undefined;
  if (model?.disabled) return undefined;
  const variant = config.smallTasks?.variant;
  if (variant && !model?.variants?.[variant]) return undefined;
  return {
    provider: providerId,
    model: modelId,
    reasoning: config.smallTasks?.reasoning ?? "none",
    ...(variant ? { variant } : {}),
  };
}

export function cleanSmallTaskOutput(raw: string, maxLength: number): string {
  const line =
    raw
      .split("\n")
      .map((part) => part.trim())
      .find((part) => part.length > 0) ?? "";
  let cleaned = line;
  while (cleaned.length >= 2) {
    const first = cleaned[0];
    const last = cleaned[cleaned.length - 1];
    if (
      (first === '"' && last === '"') ||
      (first === "'" && last === "'") ||
      (first === "`" && last === "`")
    ) {
      cleaned = cleaned.slice(1, -1).trim();
    } else {
      break;
    }
  }
  while (cleaned.endsWith(".")) cleaned = cleaned.slice(0, -1);
  return cleaned.trim().slice(0, maxLength).trim();
}

export function extractShellCommand(
  event: LeafSessionEvent,
): { callId: string; command: string } | undefined {
  if (event.type === "tool.started") {
    const { call } = event;
    const args = isObject(call.args) ? call.args : {};
    const command = typeof args.command === "string" ? args.command.trim() : "";
    if (!command) return undefined;
    if (call.name === "bash") return { callId: call.id, command };
    if (call.name === "terminal") {
      const op = typeof args.operation === "string" ? args.operation : args.op;
      if (op === "run") return { callId: call.id, command };
    }
    return undefined;
  }
  if (event.type === "approval.requested") {
    const { approval } = event;
    if (approval.tool !== "bash" && approval.tool !== "terminal") return undefined;
    if (!approval.callId) return undefined;
    const fromArg = approval.arguments?.find((arg) => arg.name === "command")?.value?.trim();
    const command = fromArg || approval.target.trim();
    return command ? { callId: approval.callId, command } : undefined;
  }
  return undefined;
}

function unwrapCommandEvent(event: Event): {
  sessionId: string;
  command: { callId: string; command: string };
  wrap: (explained: LeafSessionEvent) => Event;
} | null {
  if (event.type === "worker.event") {
    const inner = event.event;
    if (inner.type === "subagent.event") {
      const command = extractShellCommand(inner.event);
      if (!command) return null;
      return {
        sessionId: event.sessionId,
        command,
        wrap: (explained) => ({
          type: "worker.event",
          sessionId: event.sessionId,
          event: {
            type: "subagent.event",
            sessionId: inner.sessionId,
            id: inner.id,
            event: explained,
          },
        }),
      };
    }
    if (inner.type === "subagent.started" || inner.type === "subagent.finished") return null;
    const command = extractShellCommand(inner);
    if (!command) return null;
    return {
      sessionId: event.sessionId,
      command,
      wrap: (explained) => ({ type: "worker.event", sessionId: event.sessionId, event: explained }),
    };
  }
  if (event.type === "subagent.event") {
    const command = extractShellCommand(event.event);
    if (!command) return null;
    return {
      sessionId: event.sessionId,
      command,
      wrap: (explained) => ({
        type: "subagent.event",
        sessionId: event.sessionId,
        id: event.id,
        event: explained,
      }),
    };
  }
  if (event.type === "subagent.started" || event.type === "subagent.finished") return null;
  const command = extractShellCommand(event);
  if (!command || !event.sessionId) return null;
  return { sessionId: event.sessionId, command, wrap: (explained) => explained };
}

export interface SmallTasksDeps {
  config: () => HarnessConfig;
  logs: Pick<SessionStorage, "persist" | "read" | "rename" | "list">;
  publish: (event: Event) => void;
}

/** Runs lightweight background tasks (command explanations and session titles) via the configured small-tasks model. */
export class SmallTasksRuntime {
  readonly #deps: SmallTasksDeps;
  readonly #controller = new AbortController();
  readonly #inflight = new Set<Promise<void>>();
  readonly #explainedCalls = new Set<string>();
  readonly #explanationCache = new Map<string, string>();
  readonly #latestPrompt = new Map<string, string>();
  readonly #customTitles = new Set<string>();
  readonly #promptCounts = new Map<string, number>();

  constructor(deps: SmallTasksDeps) {
    this.#deps = deps;
  }

  markCustomTitle(sessionId: string): void {
    addBoundedSet(this.#customTitles, sessionId, SESSION_CACHE_LIMIT);
  }

  async renameSession(sessionId: string, title: string) {
    const session = await this.#deps.logs.rename(sessionId, title, "user");
    this.markCustomTitle(sessionId);
    const event: Event = {
      type: "session.titled",
      sessionId,
      title: session.title,
      source: "user",
    };
    await this.#deps.logs.persist(event).catch(() => undefined);
    this.#deps.publish(event);
    return session;
  }

  note(event: Event): void {
    if (this.#controller.signal.aborted) return;

    if (event.type === "session.titled" && event.source === "user") {
      this.markCustomTitle(event.sessionId);
      return;
    }

    if (isUserPromptStart(event)) {
      setBoundedMap(
        this.#latestPrompt,
        event.sessionId,
        event.prompt.trim().slice(0, 200),
        SESSION_CACHE_LIMIT,
      );
      const target = smallTasksTarget(this.#deps.config());
      if (target) {
        this.#track(this.#maybeTitleSession(event.sessionId, event.prompt, target));
      }
      return;
    }

    const commandInfo = unwrapCommandEvent(event);
    if (!commandInfo) return;
    const target = smallTasksTarget(this.#deps.config());
    if (!target) return;

    const callKey = `${commandInfo.sessionId}:${commandInfo.command.callId}`;
    if (this.#explainedCalls.has(callKey)) return;
    if (this.#explainedCalls.size >= EXPLAINED_CALLS_LIMIT) {
      const oldest = this.#explainedCalls.values().next().value;
      if (oldest) this.#explainedCalls.delete(oldest);
    }
    this.#explainedCalls.add(callKey);
    this.#track(
      this.#explainCommand(commandInfo.sessionId, commandInfo.command, commandInfo.wrap, target),
    );
  }

  async dispose(): Promise<void> {
    this.#controller.abort();
    await Promise.allSettled([...this.#inflight]);
  }

  #track(task: Promise<void>): void {
    const tracked = task.catch(() => undefined);
    this.#inflight.add(tracked);
    void tracked.finally(() => {
      this.#inflight.delete(tracked);
    });
  }

  async generate(
    system: string,
    content: string,
    options?: { signal?: AbortSignal | undefined; sessionId?: string | undefined },
  ): Promise<string> {
    const config = this.#deps.config();
    const target =
      smallTasksTarget(config) ??
      ({
        provider: config.provider,
        model: config.model,
        reasoning: "none",
        ...(config.variant ? { variant: config.variant } : {}),
      } satisfies SmallTasksTarget);
    return this.#complete(options?.sessionId, target, system, content, {
      signal: options?.signal,
      timeoutMs: 60_000,
      // A pull request text carries the repository's whole template, up to 8000 characters.
      tokens: 8000,
      characters: 40_000,
      whole: true,
    });
  }

  async #complete(
    sessionId: string | undefined,
    target: SmallTasksTarget,
    system: string,
    userContent: string,
    limits = {
      signal: undefined as AbortSignal | undefined,
      timeoutMs: SMALL_TASK_TIMEOUT_MS,
      tokens: 128,
      characters: 512,
      whole: false,
    },
  ): Promise<string> {
    const config = this.#deps.config();
    const selected: HarnessConfig = {
      ...config,
      provider: target.provider,
      model: target.model,
      reasoning: target.reasoning,
      ...(target.variant ? { variant: target.variant } : { variant: undefined }),
      failover: { enabled: false, providers: [] },
    };
    const { provider } = createProvider(selected);
    const timeout = AbortSignal.any([
      this.#controller.signal,
      AbortSignal.timeout(limits.timeoutMs),
      ...(limits.signal ? [limits.signal] : []),
    ]);
    const started = Date.now();
    let text = "";
    let usage: Usage | undefined;
    let cut = false;
    for await (const event of provider.stream(
      {
        model: target.model,
        ...(target.reasoning ? { reasoning: target.reasoning } : {}),
        ...(target.variant ? { variant: target.variant } : {}),
        system,
        tools: [],
        maxTokens: Math.min(limits.tokens, maxOutputTokens(selected)),
        messages: [{ role: "user", content: userContent }],
      },
      timeout,
    )) {
      if (event.type === "text") {
        text += event.delta;
        if (text.length > limits.characters) {
          cut = true;
          break;
        }
      } else if (event.type === "done") {
        cut = event.reason === "max_tokens";
      } else if (event.type === "usage") {
        usage = {
          input: event.input,
          output: event.output,
          cached: event.cached,
          ...(event.cacheWrite === undefined ? {} : { cacheWrite: event.cacheWrite }),
        };
      }
    }
    if (usage && sessionId) {
      const usageEvent: Event = {
        type: "usage",
        sessionId,
        usage,
        purpose: "small_tasks",
        provider: target.provider,
        model: target.model,
        durationMs: Date.now() - started,
      };
      await this.#deps.logs.persist(usageEvent).catch(() => undefined);
      this.#deps.publish(usageEvent);
    }
    // Half a text must not be published as a whole one.
    if (limits.whole && cut) throw new Error("The model's reply was cut off before its end.");
    return text;
  }

  async #explainCommand(
    sessionId: string,
    command: { callId: string; command: string },
    wrap: (explained: LeafSessionEvent) => Event,
    target: SmallTasksTarget,
  ): Promise<void> {
    const promptHint = this.#latestPrompt.get(sessionId) ?? "";
    const cacheKey = JSON.stringify([
      target.provider,
      target.model,
      promptHint.slice(0, 60),
      command.command,
    ]);
    let explanation = this.#explanationCache.get(cacheKey);
    if (!explanation) {
      const userContent = promptHint
        ? `User request context: ${promptHint}\n\nShell command:\n${command.command.slice(0, 1000)}`
        : `Shell command:\n${command.command.slice(0, 1000)}`;
      const raw = await this.#complete(sessionId, target, commandExplanationPrompt, userContent);
      explanation = cleanSmallTaskOutput(raw, 80);
      if (!explanation) return;
      if (this.#explanationCache.size >= EXPLANATION_CACHE_LIMIT) {
        const oldest = this.#explanationCache.keys().next().value;
        if (oldest) this.#explanationCache.delete(oldest);
      }
      this.#explanationCache.set(cacheKey, explanation);
    }
    const event = wrap({
      type: "tool.explained",
      sessionId,
      callId: command.callId,
      explanation,
    });
    await this.#deps.logs.persist(event);
    this.#deps.publish(event);
  }

  async #maybeTitleSession(
    sessionId: string,
    prompt: string,
    target: SmallTasksTarget,
  ): Promise<void> {
    if (this.#customTitles.has(sessionId)) return;

    const events = await this.#deps.logs.read(sessionId).catch(() => []);
    const context = collectTitleContext(events, prompt);
    if (context.customTitle) {
      this.markCustomTitle(sessionId);
      return;
    }

    const previousCount = this.#promptCounts.get(sessionId) ?? 0;
    const count = Math.max(context.prompts.length, previousCount + 1);
    setBoundedMap(this.#promptCounts, sessionId, count, SESSION_CACHE_LIMIT);

    if (count !== 1 && count !== REGENERATE_TITLE_PROMPT_COUNT) return;

    const sessions = await this.#deps.logs.list().catch(() => []);
    const existing = sessions.find((entry) => entry.id === sessionId);
    if (existing?.customTitle) {
      this.markCustomTitle(sessionId);
      return;
    }

    const input = buildTitleInput(
      count === 1 ? [prompt.trim().slice(0, 400)] : context.prompts,
      count === 1 ? [] : context.summaries,
    );
    if (!input) return;

    const raw = await this.#complete(sessionId, target, sessionTitlePrompt, input);
    const title = cleanSmallTaskOutput(raw, 72);
    if (!title || this.#customTitles.has(sessionId)) return;

    const renamed = await this.#deps.logs.rename(sessionId, title, "auto").catch(() => undefined);
    if (!renamed || renamed.customTitle) {
      if (renamed?.customTitle) this.markCustomTitle(sessionId);
      return;
    }

    const titledEvent: Event = {
      type: "session.titled",
      sessionId,
      title: renamed.title,
      source: "auto",
    };
    await this.#deps.logs.persist(titledEvent);
    this.#deps.publish(titledEvent);
  }
}

import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createSession, type SessionOptions } from "../../src/core/session/session";
import type { Event, Message, ReasoningEffort } from "../../src/core/types";
import { createAnthropic } from "../../src/providers/anthropic";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import { keepsCacheOnEffortChange } from "../../src/providers/effort-cache";
import { buildResponsesBody } from "../../src/providers/openai-responses-body";
import type { ModelEvent, ModelRequest, ProviderRuntime } from "../../src/providers/types";
import { replayMessages } from "../../src/store/events/replay";
import { ToolRegistry } from "../../src/tools/registry";

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

function runtime(
  protocol: "anthropic-messages" | "openai-responses",
  baseUrl = protocol === "openai-responses"
    ? "https://api.openai.com/v1"
    : "https://api.anthropic.com",
): ProviderRuntime {
  const model = { reasoning: true, promptCache: false };
  return {
    providerId: "p",
    protocol,
    baseUrl,
    headers: {},
    config: { thinking: "auto", transport: { retries: 0 } } as ProviderRuntime["config"],
    modelConfig: () => model as ReturnType<ProviderRuntime["modelConfig"]>,
  };
}

const anthropic = (request: ModelRequest, model = "claude-opus-5-6") =>
  buildAnthropicBody({ ...request, model }, runtime("anthropic-messages")) as {
    messages: { role: string }[];
    output_config?: unknown;
    thinking?: unknown;
  };
const openai = (request: ModelRequest) =>
  buildResponsesBody(
    { ...request, model: "gpt-6-astra" },
    runtime("openai-responses"),
    () => undefined,
  ) as { input: { type?: string }[]; reasoning?: unknown };

function prefix(shorter: unknown[], longer: unknown[]): void {
  expect(JSON.stringify(longer.slice(0, shorter.length))).toBe(JSON.stringify(shorter));
}

/** A session on a provider that records each request and can act while it answers. */
function recorded(
  cwd: string,
  requests: ModelRequest[],
  events: Event[],
  extra: Partial<SessionOptions> = {},
  during?: () => Promise<unknown>,
) {
  return createSession({
    cwd,
    provider: {
      id: "stub",
      model: "claude-opus-5-6",
      async *stream(request): AsyncIterable<ModelEvent> {
        requests.push({ ...request, messages: structuredClone(request.messages) });
        if (requests.length === 1) await during?.();
        yield { type: "text", delta: "ok" };
        yield { type: "done", reason: "end" };
      },
    },
    providerId: "stub",
    model: "claude-opus-5-6",
    system: "system",
    tools: new ToolRegistry([], { limits }),
    limits,
    maxOutputTokens: 200,
    context: { window: 100_000, reserve: 1_000 },
    loop: { maxTurns: 3, continuations: 0, parallelTools: false },
    logDir: () => join(cwd, "logs"),
    onEvent: (event) => void events.push(event),
    ...extra,
  });
}

describe("a new effort level keeps the cached prefix", () => {
  test("across runs, a steer and a restart through replay", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-effort-"));
    const requests: ModelRequest[] = [];
    const events: Event[] = [];
    let steerWith: (() => Promise<unknown>) | undefined;
    const session = recorded(cwd, requests, events, {}, async () => steerWith?.());
    let restarted: ReturnType<typeof recorded> | undefined;
    try {
      steerWith = () =>
        session.send({ type: "queue.add", text: "also this", mode: "steer", voiceShare: 90 });
      const first = (await session.send({
        type: "run",
        prompt: "start",
        reasoning: "high",
      })) as { sessionId: string };
      const { sessionId } = first;
      const next = (prompt: string, reasoning: ReasoningEffort, voiceShare: number) =>
        session.send({ type: "run", prompt, reasoning, voiceShare, sessionId });
      await next("quickly", "low", 40);
      await next("typed", "low", 6);

      const [steered, second, third] = requests.slice(-3) as [
        ModelRequest,
        ModelRequest,
        ModelRequest,
      ];
      const users = third.messages.filter((message) => message.role === "user");
      expect(users.map((message) => message.effort)).toEqual(["high", "high", "low", "low"]);
      expect(users[1]?.content).toContain("About 90% of this message was dictated");
      expect(users[2]?.content).toContain("About 40% of this message was dictated");
      expect(users[3]?.content).not.toContain("dictated");

      for (const [build, items] of [
        [anthropic, (body: ReturnType<typeof anthropic>) => body.messages],
        [openai, (body: ReturnType<typeof openai>) => body.input],
      ] as const) {
        const [a, b, c] = [steered, second, third].map((request) =>
          (build as typeof anthropic)(request),
        ) as never[];
        const list = items as (body: never) => unknown[];
        prefix(list(a as never), list(b as never));
        prefix(list(b as never), list(c as never));
      }
      expect(anthropic(third).output_config).toEqual({ effort: "high" });
      expect(anthropic(third).messages.filter((message) => message.role === "system")).toEqual([
        { role: "system", content: [], output_config: { effort: "low" } } as never,
      ]);
      expect(openai(third).reasoning).toEqual({ effort: "high", summary: "auto" });
      expect(openai(third).input.filter((item) => item.type === "configuration_update")).toEqual([
        { type: "configuration_update", reasoning: { effort: "low" } } as never,
      ]);

      const replayed = replayMessages(
        events.map((event, index) => ({ seq: index + 1, event })),
      ).messages;
      // Dictation is remembered in the person's own words, without the note.
      expect(replayed.flatMap((m) => (m.role === "user" ? (m.memorySource ?? []) : []))).toContain(
        "quickly",
      );
      restarted = recorded(cwd, requests, [], { loadHistory: async () => replayed });
      await restarted.send({ type: "run", prompt: "again", reasoning: "max", sessionId });
      const fourth = requests.at(-1) as ModelRequest;
      prefix(anthropic(third).messages, anthropic(fourth).messages);
      prefix(openai(third).input, openai(fourth).input);
      expect(anthropic(fourth).output_config).toEqual({ effort: "high" });
    } finally {
      await session.dispose();
      await restarted?.dispose();
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("keeps VR notes after dictation notes in runs and queued steers", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-effort-"));
    const requests: ModelRequest[] = [];
    const events: Event[] = [];
    const session = recorded(cwd, requests, events, {}, async () =>
      session.send({
        type: "queue.add",
        text: "also this",
        mode: "steer",
        voiceShare: 90,
        surface: "vr",
      }),
    );
    try {
      await session.send({ type: "run", prompt: "start", surface: "vr" });
      const started = events.find((event) => event.type === "session.started");
      const steered = events.find((event) => event.type === "steer.applied");
      expect(started).toMatchObject({ prompt: "start", surface: "vr" });
      expect(steered).toMatchObject({ text: "also this", surface: "vr" });
      expect(started?.time?.note).toContain("The person is wearing a VR headset");
      expect(steered?.time?.note?.split("\n\n").slice(-2)).toEqual([
        expect.stringContaining("About 90% of this message was dictated"),
        expect.stringContaining("The person is wearing a VR headset"),
      ]);
      expect(requests[0]?.messages.at(-1)?.content).toContain("The person is wearing a VR headset");
    } finally {
      await session.dispose();
      await rm(cwd, { recursive: true, force: true });
    }
  });

  const asked = (...efforts: ("auto" | ReasoningEffort)[]): ModelRequest => {
    const messages: Message[] = efforts.map((effort, index) => ({
      role: "user",
      content: `m${index}`,
      effort,
    }));
    const last = efforts.at(-1);
    return {
      model: "m",
      system: "",
      messages,
      tools: [],
      maxTokens: 100,
      ...(last && last !== "auto" ? { reasoning: last } : {}),
    };
  };
  const levels = (items: unknown[]) =>
    (items as { output_config?: { effort: string }; reasoning?: { effort: string } }[]).flatMap(
      (item) => item.output_config?.effort ?? item.reasoning?.effort ?? [],
    );

  test("auto stands for the documented default, and without one the request goes plain", () => {
    // Claude Opus 5.6 defaults to medium.
    expect(levels(anthropic(asked("auto", "medium", "high", "auto")).messages)).toEqual([
      "high",
      "medium",
    ]);
    expect(anthropic(asked("auto", "high")).output_config).toBeUndefined();
    expect(anthropic(asked("auto", "high")).thinking).toBeUndefined();
    // No documented default for gpt-6-astra.
    const plain = openai(asked("high", "auto"));
    expect(plain.reasoning).toEqual({ summary: "auto" });
    expect(levels(plain.input)).toEqual([]);
    expect(levels(openai(asked("auto", "high")).input)).toEqual(["high"]);
    // Thinking off cannot change the level, and the turn leaves no trace later.
    const older = "claude-opus-5";
    expect(levels(anthropic(asked("high", "none"), older).messages)).toEqual([]);
    expect(levels(anthropic(asked("high", "none", "low"), older).messages)).toEqual(["low"]);
    // Claude Opus 5.6 always thinks, so "none" is its lowest level.
    expect(levels(anthropic(asked("high", "none")).messages)).toEqual(["low"]);
  });

  test("only the vendors' own endpoints and supported models", () => {
    const keeps = (modelId: string, baseUrl = "https://api.anthropic.com") =>
      keepsCacheOnEffortChange({ protocol: "anthropic-messages", baseUrl, modelId });
    for (const id of ["claude-fable-5-1", "claude-opus-5", "claude-sonnet-5-5", "claude-haiku-5-5"])
      expect(keeps(id)).toBe(true);
    for (const id of ["claude-fable-5", "claude-sonnet-5", "claude-opus-4-8"])
      expect(keeps(id)).toBe(false);
    expect(keeps("claude-opus-5-6", "https://openrouter.ai/api")).toBe(false);
    const gpt = (modelId: string, protocol: "openai-responses" | "openai-chat") =>
      keepsCacheOnEffortChange({ protocol, baseUrl: "https://api.openai.com/v1", modelId });
    expect(gpt("gpt-6.1-sol", "openai-responses")).toBe(true);
    expect(gpt("gpt-5.5", "openai-responses")).toBe(false);
    expect(gpt("gpt-6-astra", "openai-chat")).toBe(false);
  });

  test("the beta header goes out with an update only", async () => {
    const seen: (string | undefined)[] = [];
    const provider = createAnthropic({
      ...runtime("anthropic-messages"),
      fetch: (async (_url: unknown, init: RequestInit) => {
        seen.push(new Headers(init.headers).get("anthropic-beta") ?? undefined);
        return new Response("no", { status: 400 });
      }) as NonNullable<ProviderRuntime["fetch"]>,
    });
    for (const request of [asked("high", "low"), asked("high", "high")]) {
      const stream = provider.stream(
        { ...request, model: "claude-opus-5-6" },
        new AbortController().signal,
      );
      await expect(Array.fromAsync(stream)).rejects.toThrow();
    }
    expect(seen).toEqual(["mid-conversation-output-config-2026-07-01", undefined]);
  });
});

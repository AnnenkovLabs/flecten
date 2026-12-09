import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PromptStability } from "../../src/app/prompt-stability";
import type { SystemPrompt } from "../../src/app/session-config";
import {
  checkStablePrefix,
  recordProviderContextTokens,
  resetStablePrefix,
} from "../../src/core/loop/prefix-guard";
import { streamAssistant } from "../../src/core/loop/stream";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import type { Message } from "../../src/core/types";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((d) => rm(d, { recursive: true, force: true })));
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function makeTempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-prefix-cache-"));
  dirs.push(dir);
  return dir;
}

describe("Prefix and KV-cache stability", () => {
  test("PromptStability keeps open sessions frozen across sessionFrozen repo-map refreshes", () => {
    const tools = new ToolRegistry([], { limits });
    const makePrompt = (repoMap: string): SystemPrompt => ({
      system: `STATIC\n\n${repoMap}\n\n# Environment\nbranch: main`,
      systemParts: [
        { text: "STATIC" },
        { text: repoMap, workingLanguage: "en", sessionFrozen: true },
        { text: "# Environment\nbranch: main", dynamic: true },
      ],
      stamp: {
        version: "v1",
        base: "b1",
        hash: repoMap,
        tokens: 10,
        maxTokens: 100,
        overBudget: false,
        parts: [],
      },
    });
    const p1 = makePrompt("## Repository Map\n- a.ts");
    const p2 = makePrompt("## Repository Map\n- a.ts\n- b.ts");
    const stability = new PromptStability(p1, tools);
    stability.note(
      { type: "session.started", sessionId: "s1", provider: "p", model: "m", prompt: "hi" },
      p1,
    );
    expect(stability.beginRefresh(p2, tools, false)).toBe(false);
    expect(stability.resolve("s1", p2, false)).toBe(p1);
    expect(stability.resolve("s-new", p2, false)).toBe(p2);
    expect(stability.stabilizeRole("s1", "worker", p1, tools)).toBe(p1);
    expect(stability.stabilizeRole("s1", "worker", p2, tools)).toBe(p1);
  });

  test("streamAssistant uses calibrated tokens for maxTokens and latest replayable output for requestTokens", async () => {
    const cwd = await makeTempDir();
    const seen: ModelRequest[] = [];
    const events: LoopEvent[] = [];
    const provider: ModelProvider = {
      id: "spy",
      model: "m",
      async *stream(req) {
        seen.push(req);
        yield { type: "usage", input: 500, output: 100, cached: 0, reasoning: 80 };
        yield { type: "route", provider: "fallback", model: "m2", reason: "retry" };
        yield { type: "usage", input: 4_000, output: 200, cached: 0, reasoning: 150 };
        yield { type: "usage", input: 4_000, output: 300, cached: 0, reasoning: 240 };
        yield { type: "done", reason: "end" };
      },
    };
    const messages: Message[] = [{ role: "user", content: "hi" }];
    recordProviderContextTokens(messages, 9_000, messages.length);
    await streamAssistant(
      messages,
      {
        provider,
        tools: new ToolRegistry([], { limits }),
        system: "sys",
        signal: new AbortController().signal,
        maxTokens: 4_000,
        contextWindow: 10_000,
        reserveTokens: 1_000,
        parallelTools: true,
        dictionary: {
          observe: () => undefined,
          delivery: async () => ({ role: "user", content: "D".repeat(400) }),
        } as unknown as NonNullable<LoopOptions["dictionary"]>,
        toolContext: {
          sessionId: "s-prefix",
          cwd,
          logDir: join(cwd, "logs"),
          limits,
          reads: new ReadTracker(),
        },
      },
      { input: 0, output: 0, cached: 0 },
      (e) => events.push(e),
    );
    expect(seen[0]?.maxTokens).toBeLessThan(1_000);
    const providerUsage = events.find((e) => e.type === "context.usage" && e.source === "provider");
    expect(providerUsage).toMatchObject({ used: 4_060 });
  });

  test("checkStablePrefix catches mid-page and tail drift without emitting persistent notices", () => {
    const events: LoopEvent[] = [];
    const messages: Message[] = [
      { role: "user", content: "task" },
      { role: "assistant", content: "step 1", reasoning: "", toolCalls: [] },
    ];
    expect(checkStablePrefix(messages, "sys", (e) => events.push(e), "tools-v1")).toEqual({
      drifted: false,
    });
    messages[1] = { role: "assistant", content: "mutated step 1", reasoning: "", toolCalls: [] };
    expect(checkStablePrefix(messages, "sys", (e) => events.push(e), "tools-v1")).toEqual({
      drifted: true,
    });
    expect(events.some((e) => e.type === "notice.applied")).toBe(false);
    expect(() => checkStablePrefix(messages, "sys", (e) => events.push(e), "tools-v2")).toThrow(
      "stable prefix changed",
    );
    resetStablePrefix(messages);
  });
});

import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { visibleMemory } from "../../src/core/memory/delivery";
import { MemoryRuntime } from "../../src/core/memory/runtime";
import { memoryDigest } from "../../src/core/memory/sources";
import { createSession } from "../../src/core/session/session";
import type { Event, SessionId } from "../../src/core/types";
import { replayMessages } from "../../src/store/events/replay";
import { MemoryStore } from "../../src/store/memory";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

test("mass withdrawal invalidates every stale record append-only without mutating earlier prefix, fires once, and survives replay", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "memory-withdrawal-"));
  const store = new MemoryStore({ cwd });
  const limits = {
    maxOutputBytes: 50000,
    maxOutputLines: 2000,
    bashTimeoutMs: 10000,
    readLimitLines: 2000,
  };
  const quote = "The original delivery convention was explicitly approved for earlier test data.";
  try {
    const records = [];
    for (let index = 0; index < 24; index += 1)
      records.push(
        await store.put({
          key: `delivery/${index}`,
          kind: "context",
          summary: `Delivery convention ${index}`,
          content: `WITHDRAWN_BODY_${index}: use this old convention.`,
          reason: "Earlier agreement.",
          cues: [],
          priority: "normal",
          topics: ["Delivery"],
          sources: [
            {
              role: "user",
              quote,
              reference: "user:0",
              sessionId: "prior",
              digest: memoryDigest(quote),
            },
          ],
        }),
      );
    const provider = scriptedProvider([
      [
        ...records.map((record, index) => ({
          type: "tool_call" as const,
          id: `read-${index}`,
          name: "memory",
          args: { operation: "read", id: record.id },
        })),
        { type: "done", reason: "tool_use" },
      ],
      [
        { type: "text", delta: "Reviewed" },
        { type: "done", reason: "end" },
      ],
    ]);
    const options = {
      cwd,
      memory: store,
      provider,
      providerId: "test",
      model: "test",
      system: "Project instructions",
      responseFormat: "conversation" as const,
      tools: new ToolRegistry(builtinTools(), { limits }),
      limits,
      maxOutputTokens: 2000,
      context: { window: 100000, reserve: 2000 },
      loop: { maxTurns: 4, continuations: 0, parallelTools: false },
      logDir: (id: string) => join(cwd, ".flecten", "sessions", id, "logs"),
    };
    const first = createSession(options);
    const events: Event[] = [];
    first.subscribe((event) => events.push(event));
    await first.send({ type: "run", prompt: "Review the conventions" });
    await first.dispose();
    for (let offset = 0; offset < records.length; offset += 8)
      await store.reconcile({
        save: [],
        forget: records
          .slice(offset, offset + 8)
          .map((record) => ({ id: record.id, expectedRevision: record.revision })),
      });
    const envelopes = events.map((event, index) => ({ seq: index + 1, event }));
    const history = replayMessages(envelopes).messages;
    const prefixBefore = structuredClone(history);
    expect(history.filter((message) => message.content.includes("WITHDRAWN_BODY_"))).toHaveLength(
      24,
    );
    const runtime = new MemoryRuntime({
      port: store,
      sessionId: "restored",
      system: options.system,
      messages: () => history,
    });
    const notice = await runtime.refresh(0);
    expect(notice?.references).toHaveLength(24);
    expect(notice?.references.every((ref) => ref.level === "invalidated")).toBe(true);
    // Append-only invalidation keeps earlier prefix messages byte-identical for KV-cache preservation.
    expect(history).toEqual(prefixBefore);
    expect(notice?.text).toContain("withdrawn");
    expect(notice?.text).toContain(records[0]?.id ?? "");
    if (!notice) throw new Error("Missing withdrawal event");
    history.push({
      role: "user",
      content: notice.text,
      synthetic: true,
      memoryReferences: notice.references,
    });
    // Single-fire: once invalidated in visibleMemory, subsequent refreshes do not re-trigger.
    expect(await runtime.refresh(0)).toBeUndefined();
    const visible = visibleMemory(history);
    expect(records.every((record) => visible.get(record.id)?.level === "invalidated")).toBe(true);

    const event: Event = { type: "memory.context", sessionId: "restored" as SessionId, ...notice };
    const restored = replayMessages([...envelopes, { seq: envelopes.length + 1, event }]).messages;
    expect(restored.slice(0, prefixBefore.length)).toEqual(prefixBefore);
    const restoredVisible = visibleMemory(restored);
    expect(records.every((record) => restoredVisible.get(record.id)?.level === "invalidated")).toBe(
      true,
    );

    const nextProvider = scriptedProvider([
      [
        { type: "text", delta: "Use current rules" },
        { type: "done", reason: "end" },
      ],
    ]);
    const nextEvents: Event[] = [];
    const next = createSession({
      ...options,
      provider: nextProvider,
      sessionId: "restored",
      loadHistory: async () => restored,
    });
    next.subscribe((e) => nextEvents.push(e));
    await next.send({ type: "run", sessionId: "restored", prompt: "Continue" });
    expect(nextEvents.some((e) => e.type === "memory.context")).toBe(false);
    expect(nextProvider.requests[0]?.messages.slice(0, prefixBefore.length)).toEqual(prefixBefore);
    expect(
      nextProvider.requests[0]?.messages.some(
        (message) =>
          message.role === "user" &&
          message.content.includes("# Project memory update") &&
          message.memoryReferences?.length === 24,
      ),
    ).toBe(true);
    await next.dispose();
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});

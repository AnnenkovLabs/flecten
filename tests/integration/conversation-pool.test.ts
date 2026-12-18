import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createConversation } from "../../src/app/conversation";
import { conversationOptions } from "../../src/app/conversation-options";
import { SessionPool } from "../../src/app/session-pool";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { ToolResult } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

test("the first message can start Worker in a new chat when the idle cache is full", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-conversation-pool-"));
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  const answer: ModelEvent[] = [
    { type: "text", delta: "<summary>Finished.</summary>" },
    { type: "done", reason: "end" },
  ];
  const start: ModelEvent[] = [
    {
      type: "tool_call",
      id: "start",
      name: "worker",
      args: { operation: "start", task: "Check the project." },
    },
    { type: "done", reason: "tool_use" },
  ];
  const worker = scriptedProvider([answer]);
  const pool = new SessionPool({
    maxActive: () => 4,
    create: async (sessionId) => {
      const talker = scriptedProvider(sessionId === "s_new" ? [start, answer] : [answer]);
      return createConversation(
        {
          cwd,
          ...(sessionId ? { sessionId } : {}),
          provider: talker,
          providerId: "fake",
          model: "fake",
          tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
          system: "test",
          limits: config.tools,
          maxOutputTokens: 2000,
          context: { window: 100_000, reserve: 2000 },
          loop: { ...config.loop, maxTurns: 4 },
          logDir: (id) => join(cwd, id, "logs"),
        },
        {
          events: [],
          configure: async (current, execute) => {
            const roles = await conversationOptions(current, config, [], execute);
            return {
              talker: { ...roles.talker, provider: talker },
              worker: { ...roles.worker, provider: worker },
            };
          },
        },
      );
    },
  });
  const results: ToolResult[] = [];
  pool.subscribe((event) => {
    if (event.sessionId === "s_new" && event.type === "tool.finished") results.push(event.result);
  });
  try {
    // Eight idle conversations plus the focused one.
    for (let i = 0; i < 9; i++) {
      await pool.send({ type: "run", sessionId: `s_${i}`, prompt: "Hello" });
    }
    await pool.send({ type: "run", sessionId: "s_new", prompt: "Check the project." });
    expect(results).toMatchObject([{ ok: true, data: { state: "running" } }]);
    expect(pool.getSessionId()).toBe("s_new");
    expect(pool.activity()).toHaveLength(9);
    expect(pool.activity().map((entry) => entry.sessionId)).toContain("s_new");
  } finally {
    await pool.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});

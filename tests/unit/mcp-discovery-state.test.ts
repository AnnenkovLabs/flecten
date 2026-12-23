import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

test("loading cannot exceed the durable checkpoint schema across several searches", async () => {
  const limits = {
    maxOutputBytes: 50_000,
    maxOutputLines: 2000,
    bashTimeoutMs: 1000,
    readLimitLines: 100,
  };
  const tools = Array.from({ length: 129 }, (_, index) =>
    defineTool({
      name: `mcp_test_${index}`,
      description: "External fixture",
      source: "mcp",
      schema: z.object({}),
      async execute() {
        return { ok: true, output: "" };
      },
    }),
  );
  const registry = new ToolRegistry(tools, { limits, deferred: true });
  const cwd = await mkdtemp(join(tmpdir(), "flecten-discovery-limit-"));
  const context = {
    cwd,
    sessionId: "s_test",
    signal: AbortSignal.timeout(1000),
    logDir: cwd,
    limits,
    reads: new ReadTracker(),
  };
  try {
    const load = (names: string[]) =>
      registry.run({ id: "selection", name: "tool_search", args: { names } }, context);
    const names = tools.map((tool) => tool.name);
    expect(await load(names.slice(0, 80))).toMatchObject({ ok: true });
    expect(await load(names.slice(80, 82))).toMatchObject({ ok: true });
    expect(registry.loadedTools()).toEqual(names.slice(2, 82));
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});

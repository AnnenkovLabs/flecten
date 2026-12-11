import { expect, test } from "bun:test";
import { rm } from "node:fs/promises";
import type { ToolResult } from "../../src/core/types";
import { moduleFixture } from "../helpers/modules";

test("Talker exposes module inspection without activation, invocation or deactivation", async () => {
  const f = await moduleFixture({ conversation: true });
  const results: ToolResult[] = [];
  try {
    await f.app.acceptTrust();
    f.app.session.subscribe((event) => {
      if (event.type === "tool.finished") results.push(event.result);
    });
    const actions = [
      { operation: "list" },
      { operation: "activate", name: "studio" },
      { operation: "call", name: "studio", tool: "measure", arguments: { seconds: 1 } },
      { operation: "deactivate", name: "studio" },
    ];
    f.script((_input, index) => {
      const args = actions[index];
      return args ? { name: "module", args } : "Inspection finished.";
    });
    await f.app.session.send({ type: "run", sessionId: "inspection", prompt: "Inspect modules." });
    expect(results.map((result) => result.ok)).toEqual([true, false, false, false]);
    expect((await f.app.modules.state("inspection")).active).toEqual([]);
    const tool = (
      (f.requests[0]?.tools ?? []) as Array<{
        function: {
          name: string;
          parameters: {
            oneOf?: Array<{ properties: { operation: { const: string } } }>;
            properties?: { operation?: { enum?: string[] } };
          };
        };
      }>
    ).find((tool) => tool.function.name === "module");
    const ops =
      tool?.function.parameters.properties?.operation?.enum ??
      tool?.function.parameters.oneOf?.map((item) => item.properties.operation.const);
    expect(ops).toEqual(["list", "status", "tools", "read"]);
  } finally {
    await f.close();
    await rm(f.cwd, { recursive: true, force: true });
  }
});

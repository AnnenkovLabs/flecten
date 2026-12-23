import { expect, test } from "bun:test";
import { permissionRequest } from "../../src/core/loop/permission-request";
import { createMcpTool } from "../../src/mcp/tools";
import { holdRefusal, setHold } from "../../src/security/holds";
import type { ToolContext } from "../../src/tools/types";

test("while planning, a connector tool runs only when its server calls it read-only", async () => {
  const sessionId = "s_plan_hold";
  const context = { cwd: process.cwd(), sessionId } as ToolContext;
  const refusal = async (readOnlyHint?: boolean) => {
    const tool = createMcpTool(
      "tracker",
      { timeoutMs: 1000 } as Parameters<typeof createMcpTool>[1],
      { callTool: async () => ({}) },
      { name: "issue", inputSchema: { type: "object" }, annotations: { readOnlyHint } },
      "mcp_tracker_issue",
    );
    if (!tool) throw new Error("no tool");
    const request = await permissionRequest({ id: "c", name: tool.name, args: {} }, tool, context);
    if (!request) throw new Error("no request");
    // The hint opens nothing else: the call is still an unbounded connector call.
    expect(request).toMatchObject({ action: "mcp", safety: "unbounded" });
    return holdRefusal(request);
  };

  expect(await refusal()).toBeUndefined();
  setHold(sessionId, "plan", true);
  expect(await refusal()).toContain("a plan is being made");
  expect(await refusal(false)).toContain("a plan is being made");
  expect(await refusal(true)).toBeUndefined();
  setHold(sessionId, "plan", false);
});

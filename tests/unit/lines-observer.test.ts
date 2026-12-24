import { expect, test } from "bun:test";
import { LinesObserver } from "../../src/daemon/lines";
import type { Workspace } from "../../src/daemon/workspace";

const approval = (id: string, callId: string) => ({
  type: "approval.requested",
  sessionId: "s1",
  approval: { id, callId, tool: "bash", target: "bun install", reason: "ask", action: "shell" },
});
const explained = (callId: string) => ({
  type: "tool.explained",
  sessionId: "s1",
  callId,
  explanation: "Installs the packages",
});

test("a waiting command carries its plain explanation, whichever of the two comes first", () => {
  const sent: Record<string, unknown>[] = [];
  const observer = new LinesObserver();
  observer.sink = (event) => sent.push(event);
  observer.home = {} as Workspace;
  const project = { id: "p", cwd: "/p", retainTask: () => () => {} };
  observer.observe(project, { type: "session.started", sessionId: "s1", origin: "lines" });

  observer.observe(project, explained("early"));
  expect(sent).toHaveLength(0);
  observer.observe(project, approval("a1", "early"));
  expect(sent.at(-1)).toMatchObject({
    pending: { approval: { id: "a1", explanation: "Installs the packages" } },
  });

  observer.observe(project, approval("a2", "late"));
  observer.observe(project, explained("late"));
  expect(sent.at(-1)).toMatchObject({
    sessionId: "s1",
    explained: { callId: "late", text: "Installs the packages" },
  });
});

import { expect, spyOn, test } from "bun:test";
import { linesHandlers } from "../../src/app/lines-handlers";
import { ApprovalWaiters } from "../../src/core/session/approvals";
import { DaemonClient } from "../../src/daemon/client";
import { PermissionEngine } from "../../src/security/permissions";
import { fixture, reply } from "../helpers/lines";

test("lines.inbox.respond allows the pending approval of a delegated task", async () => {
  await fixture([reply()], async (app, project) => {
    const home = app.lines;
    if (!home) throw new Error("Missing Lines workspace");
    const line = home.first;
    const { sessionId } = await line.tasks.delegate(
      { project, title: "Build", brief: "Build", sandbox: false },
      line.signal,
    );
    const engine = new PermissionEngine({ rules: [{ action: "shell", policy: "ask" }] });
    const waiters = new ApprovalWaiters({
      permissions: () => engine,
      timeoutMs: () => 10000,
      emit: () => {},
    });
    const request = { action: "shell" as const, tool: "bash", cwd: project, sessionId };
    const id = engine.decide(request).approvalId;
    if (!id) throw new Error("Missing approval");
    const result = waiters
      .gate(sessionId)
      .wait({ id, request, reason: "Build", callId: "call" }, line.signal);
    const approval = waiters.pending()[0];
    await home.relay({
      kind: "task",
      project,
      sessionId,
      state: "waiting_approval",
      pending: { approval },
      source: project,
      body: "Build",
      trust: "relay",
      dedupeKey: id,
    });
    const itemId = "approval:lines:" + id;
    expect(home.state().inbox[0]).toMatchObject({
      id: itemId,
      project,
      sessionId,
      requestId: id,
      title: "bash",
      task: "Build",
      action: "shell",
      detail: "bash",
    });
    await home.relay({
      kind: "task",
      project,
      sessionId,
      explained: { callId: "call", text: "Builds the project" },
      source: project,
      body: "",
      trust: "relay",
      dedupeKey: "explained",
    });
    expect(home.state().inbox[0]?.explanation).toBe("Builds the project");
    const send = spyOn(DaemonClient.prototype, "send").mockImplementation(async (_, command) => {
      expect(command).toMatchObject({
        type: "approval.respond",
        id,
        sessionId,
        decision: "allow_once",
      });
      if (command.decision === "allow_once")
        await waiters.respond(String(command.id), command.decision);
      return { ok: true };
    });
    try {
      await linesHandlers(app)["lines.inbox.respond"]({
        type: "lines.inbox.respond",
        itemId,
        response: { approval: "allow_once" },
      });
      expect(await result).toMatchObject({ choice: "allow_once", by: "user" });
      expect(home.state().inbox).toHaveLength(0);
      expect(line.book.journal.at(-1)).toMatchObject({
        act: "person.allowed",
        title: "Build",
        note: "bash",
        project,
      });
    } finally {
      send.mockRestore();
      waiters.dispose();
    }
  });
});

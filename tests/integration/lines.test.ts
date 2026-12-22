import { expect, spyOn, test } from "bun:test";
import { mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { linesHandlers } from "../../src/app/lines-handlers";
import { type AppService, createAppService } from "../../src/app/service";
import { ApprovalWaiters } from "../../src/core/session/approvals";
import type { Event } from "../../src/core/types";
import { DaemonClient } from "../../src/daemon/client";
import { type Daemon, startDaemon } from "../../src/daemon/daemon";
import { critical } from "../../src/lines/approval-risk";
import type { ModelEvent } from "../../src/providers/types";
import { PermissionEngine } from "../../src/security/permissions";
import { FAKE_RUNTIME, waitFor } from "../helpers/daemon";
import { scriptedProvider } from "../helpers/fake-provider";
import { fixture, person, reply, tool } from "../helpers/lines";

test("Lines gates events, wakes on due threads, releases messages on return and scopes delegated tasks", async () => {
  const profile = await realpath(await mkdtemp(join(tmpdir(), "flecten-lines-")));
  const home = join(profile, "lines");
  const project = join(profile, "project");
  const before = {
    FLECTEN_PROFILE: process.env.FLECTEN_PROFILE,
    FLECTEN_CONFIG: process.env.FLECTEN_CONFIG,
    FLECTEN_LINES: process.env.FLECTEN_LINES,
  };
  let daemon: Daemon | undefined;
  let app: AppService | undefined;
  try {
    process.env.FLECTEN_PROFILE = profile;
    delete process.env.FLECTEN_CONFIG;
    process.env.FLECTEN_LINES = "1";
    await mkdir(project);
    await mkdir(home);
    const past = (hours: number) => new Date(Date.now() - hours * 3600000).toISOString();
    await Bun.write(
      join(home, "activity.jsonl"),
      JSON.stringify({ at: past(7), device: "phone" }) + "\n",
    );
    const config = join(profile, "project-config.json");
    await Bun.write(
      config,
      JSON.stringify({
        lines: { enabled: false },
        conversation: { enabled: false },
        useDefaults: false,
        catalog: { autoRefresh: false },
      }),
    );
    daemon = await startDaemon({
      profile,
      runtime: FAKE_RUNTIME,
      env: {
        PATH: process.env.PATH,
        HOME: profile,
        FLECTEN_CONFIG: config,
        FLECTEN_TELEMETRY: "0",
        FLECTEN_NO_REPO_MAP: "1",
      },
    });
    const gate = (act: boolean): ModelEvent[] => [
      { type: "text", delta: JSON.stringify({ act, reason: "gate decision" }) },
      { type: "done", reason: "end" },
    ];
    const call = (name: string, id: string, args: unknown): ModelEvent[] => [
      { type: "tool_call", id, name, args },
      { type: "done", reason: "tool_use" },
    ];
    const say = (id: string, threads: string[] = []) =>
      call("say", id, { text: id, threads, done: true });
    const delegate = (id: string) =>
      call("delegate", id, { project, title: "List files", brief: "List files", sandbox: false });
    const model = scriptedProvider([
      gate(false),
      say("due", ["due"]),
      gate(true),
      say("news"),
      delegate("work"),
      say("started"),
      delegate("outside"),
      say("refused"),
    ]);
    app = await createAppService(home, null, undefined, model);
    const runtime = app.lines;
    if (!runtime) throw new Error("Missing Lines workspace");
    const line = runtime.first;
    const { book } = line;
    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const handlers = linesHandlers(app);
    const event = (dedupeKey: string) =>
      handlers["lines.event"]({
        type: "lines.event",
        kind: "plugin",
        source: "Mail",
        trust: "relay",
        body: "New mail",
        dedupeKey,
      });
    await runtime.update(book.line.id, { initiative: true });
    await event("first");
    expect(book.journal.at(-1)).toMatchObject({ decision: "skipped", reason: "gate decision" });
    expect(events.some((e) => e.type === "session.started")).toBe(false);
    expect(model.requests).toHaveLength(1);

    await handlers["lines.threads.save"]({
      type: "lines.threads.save",
      lineId: book.line.id,
      thread: {
        id: "due",
        title: "Reminder",
        description: "Send a reminder",
        status: "todo",
        waitingOn: "lines",
        due: past(25),
        source: { kind: "message", ref: "reminder", quote: "Remind me" },
      },
    });
    await line.tick(new Date().setHours(0, 0, 0, 0), false);
    await waitFor(() => book.journal.at(-1)?.decision !== "woke");
    expect(book.journal.at(-1)).toMatchObject({ decision: "spoke", toolCallId: "due" });
    expect(book.thread("due").waitingOn).toBeNull();
    const receipt = (id: string) =>
      events.findLast((e) => e.type === "tool.finished" && e.call.id === id);
    expect(receipt("due")).toMatchObject({
      result: { data: { delivered: true, proactive: true } },
    });

    expect(runtime.state().presence.state).toBe("away");
    await event("second");
    expect(receipt("news")).toMatchObject({ result: { data: { delivered: false, held: "away" } } });
    await runtime.activity("desktop");
    expect(receipt("news")).toMatchObject({ result: { data: { delivered: true } } });
    expect(book.digest).toHaveLength(0);

    await line.voice.person(
      { type: "run", prompt: "List files in " + project },
      { device: "desktop", input: "text" },
    );
    // The person waits for this turn: little thinking, and no notice about settings that say the same.
    expect(model.requests.at(-1)?.reasoning).toBe("low");
    await line.memory.notices();
    await line.memory.changed("lines.json");
    expect(await line.memory.notices()).toEqual([]);
    expect(receipt("work")).toMatchObject({ result: { ok: true } });
    const task = book.tasks[0];
    if (!task?.threadId) throw new Error("Missing delegated task");
    expect(book.thread(task.threadId)).toMatchObject({
      waitingOn: "lines",
      task: { project, sessionId: task.sessionId },
    });
    await handlers["lines.line.create"]({
      type: "lines.line.create",
      name: "Other",
      projects: [join(profile, "other")],
    });
    await waitFor(() => !!receipt("outside"));
    expect(receipt("outside")).toMatchObject({
      result: {
        ok: false,
        error: expect.stringContaining("This project is not one of yours. It belongs to Lines."),
      },
    });
    expect(runtime.find("other").book.tasks).toHaveLength(0);
  } finally {
    await app?.dispose();
    await daemon?.stop();
    for (const [name, value] of Object.entries(before)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    await rm(profile, { recursive: true, force: true });
  }
}, 30000);

test("the model, reasoning and variant of a line reach its requests, and low is the default", async () => {
  await fixture([reply(), reply()], async (app, _project, model) => {
    const home = app.lines;
    if (!home) throw new Error("Missing Lines workspace");
    await home.first.voice.person({ type: "run", prompt: "One" }, person);
    expect(model.requests.at(-1)?.reasoning).toBe("low");
    await home.update("lines", {
      model: { provider: "p", model: "chosen", reasoning: "high", variant: "priority" },
    });
    await home.first.voice.person({ type: "run", prompt: "Two" }, person);
    expect(model.requests.at(-1)).toMatchObject({ reasoning: "high", variant: "priority" });
  });
}, 30000);

test("a screenshot sent to a line from a project chat stays with the message and with its task", async () => {
  await fixture([reply()], async (app, project) => {
    const home = app.lines;
    if (!home) throw new Error("Missing Lines workspace");
    const line = home.first;
    const path = join(project, "shot.png");
    await Bun.write(path, Buffer.from("iVBORw0KGgo=", "base64"));
    const text = `Fix this @${path}`;
    const commands: Record<string, unknown>[] = [];
    await linesHandlers(app)["lines.send"]({
      type: "lines.send",
      lineId: line.book.line.id,
      text,
      context: [],
      origin: person,
      attachments: [path],
      inlineImages: [{ start: 9, path, label: "Image 1" }],
    });
    await waitFor(() => line.book.journal.some((e) => e.text === text));
    const message = line.book.journal.find((e) => e.text === text);
    const send = spyOn(DaemonClient.prototype, "send").mockImplementation(async (_, command) => {
      commands.push(command);
      return { ok: true };
    });
    try {
      await line.tasks.delegate(
        { project, title: "Fix", brief: "Fix", sandbox: false, attach: [message?.id ?? ""] },
        line.signal,
      );
    } finally {
      send.mockRestore();
    }
    expect(commands.find((c) => c.type === "run")).toMatchObject({ attachments: [path] });
  });
}, 30000);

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
    const result = waiters.gate(sessionId).wait({ id, request, reason: "Build" }, line.signal);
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
    });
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
    } finally {
      send.mockRestore();
      waiters.dispose();
    }
  });
});

test("only outside paths and sandboxed workspace risks are routine", () => {
  const outside = { action: "external_path" };
  const clean = { action: "shell", risks: [{ id: "rm-recursive" }] };
  expect(critical(outside, false, "agent")).toBe(false);
  expect(critical(clean, true, "agent")).toBe(false);
  expect(critical(clean, false, "agent")).toBe(true);
  expect(critical({ action: "shell", risks: [{ id: "git-push-force" }] }, true, "agent")).toBe(
    true,
  );
  expect(critical({ action: "shell" }, true, "agent")).toBe(true);
  expect(critical(outside, true, "confirm")).toBe(true);
  expect(critical(undefined, true, "agent")).toBe(true);
});

test("a line answers a routine approval in a background turn and leaves a human-only one to the person", async () => {
  const id = (name: string) => name + "-approval";
  const approve = (name: string, project: string, sessionId: string) =>
    tool("tasks", {
      operation: "approve",
      project,
      sessionId,
      approvalId: id(name),
      decision: "allow_once",
    });
  const scripts = [reply(), reply(), reply(), reply()];
  await fixture(scripts, async (app, project, model) => {
    const home = app.lines;
    if (!home) throw new Error("Missing Lines workspace");
    const line = home.first;
    const { sessionId } = await line.tasks.delegate(
      { project, title: "Build", brief: "Build", sandbox: false },
      line.signal,
    );
    scripts[0] = approve("routine", project, sessionId);
    scripts[2] = approve("human", project, sessionId);
    const pending = new Map<string, Record<string, unknown>>();
    const view = (name: string, humanOnly?: true) => ({
      id: id(name),
      action: "external_path",
      tool: "write",
      target: "/srv/data/" + name,
      reason: "Outside the project",
      createdAt: Date.now(),
      expiresAt: Date.now() + 60000,
      ...(humanOnly ? { humanOnly } : {}),
    });
    const answered: string[] = [];
    const send = spyOn(DaemonClient.prototype, "send").mockImplementation(async (_, command) => {
      if (command.type === "approval.respond") {
        answered.push(String(command.id));
        pending.delete(String(command.id));
        return { ok: true };
      }
      return {
        ok: true,
        info: { accessMode: "agent" },
        state: {
          running: true,
          sessionState: {
            sessionId,
            epoch: "e",
            revision: 1,
            phase: "running",
            running: true,
            interrupted: false,
            turns: 1,
            queue: [],
            approvals: [...pending.values()],
            jobs: [],
          },
        },
      };
    });
    const relay = (name: string, humanOnly?: true) => {
      const approval = view(name, humanOnly);
      pending.set(approval.id, approval);
      return home.relay({
        kind: "task",
        project,
        sessionId,
        state: "waiting_approval",
        pending: { approval },
        source: project,
        body: "Needs " + name,
        trust: "relay",
        dedupeKey: approval.id,
      });
    };
    try {
      await relay("routine");
      expect(answered).toEqual([id("routine")]);
      expect(home.state().inbox).toHaveLength(0);
      expect(
        line.book.journal.some(
          (e) => e.kind === "action" && e.reason.includes("/srv/data/routine"),
        ),
      ).toBe(true);
      await relay("human", true);
      expect(answered).toEqual([id("routine")]);
      expect(home.state().inbox).toMatchObject([{ kind: "approval", requestId: id("human") }]);
      expect(model.requests.length).toBeGreaterThan(2);
    } finally {
      send.mockRestore();
    }
  });
});

test("lines.undo reopens a thread closed by the line", async () => {
  await fixture(
    [
      tool("threads", { operation: "close", id: "ship", status: "done", reason: "Published" }),
      reply(),
    ],
    async (app) => {
      const line = app.lines?.first;
      if (!line) throw new Error("Missing line");
      const initial = await line.book.upsert(
        {
          id: "ship",
          title: "Ship",
          description: "Release",
          notes: "Ready",
          waitingOn: "person",
          status: "todo",
          source: { kind: "task", ref: "release", quote: "Ship" },
        },
        true,
      );
      await line.voice.person({ type: "run", prompt: "Close it" }, person);
      expect(initial.status).toBe("done");
      const entry = line.book.journal.find((e) => e.kind === "action" && e.undo);
      if (!entry) throw new Error("Missing action");
      await linesHandlers(app)["lines.undo"]({
        type: "lines.undo",
        lineId: line.book.line.id,
        entryId: entry.id,
      });
      expect(entry.undone).toBe(true);
      expect(line.book.open).toMatchObject([{ id: "ship", status: "todo", notes: "Ready" }]);
    },
  );
});

test("hand_off moves a thread and its task and wakes the receiving line", async () => {
  await fixture(
    [
      reply(),
      tool("threads", {
        operation: "hand_off",
        id: "build",
        to: "release",
        note: "Check the release",
      }),
      reply(),
      reply(),
    ],
    async (app, project, model) => {
      const home = app.lines;
      if (!home) throw new Error("Missing Lines workspace");
      await home.create({ name: "Release", template: "github", projects: [project] });
      const other = home.find("release");
      await waitFor(() =>
        other.book.journal.some((e) => e.kind === "first_run" && e.decision !== "woke"),
      );
      const line = home.first;
      const task = await line.tasks.delegate(
        { project, title: "Build", brief: "Build", sandbox: false },
        line.signal,
      );
      await line.voice.person({ type: "run", prompt: "Hand it over" }, person);
      await waitFor(() =>
        other.book.journal.some((e) => e.kind === "thread" && e.decision !== "woke"),
      );
      expect(line.book.threads).toHaveLength(0);
      expect(line.book.tasks).toHaveLength(0);
      expect(other.book.thread(task.threadId)).toMatchObject({
        handedFrom: "Lines",
        waitingOn: "lines",
        task: { project, sessionId: task.sessionId },
      });
      expect(other.book.tasks[0]).toMatchObject(task);
      expect(
        model.requests.some((r) =>
          r.messages.some(
            (m) =>
              m.content.includes("Reason: handed over") && m.content.includes("Check the release"),
          ),
        ),
      ).toBe(true);
    },
  );
});

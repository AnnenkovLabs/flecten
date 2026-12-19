import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createAppService } from "../../src/app/service";
import type { Event } from "../../src/core/types";

/** Twin keeps one context per chat, so only the newest wake message tells the moment. */
const moment = (body: string): string | undefined =>
  ["prepare", "checkpoint", "final"]
    .map((name) => ({ name, at: body.lastIndexOf(`# Moment: ${name}`) }))
    .filter(({ at }) => at >= 0)
    .sort((a, b) => b.at - a.at)[0]?.name;

const cleanup: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const task of cleanup.splice(0)) await task();
});

test.each([
  ["conversation", true],
  ["single-session", false],
] as const)(
  "Twin final revision stays in the same %s session, preserves history, and never duplicates the assistant reply",
  async (_label, conversationEnabled) => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-twin-barge-in-"));
    const chatRequests: Record<string, unknown>[] = [];
    const twinDelegateRequests: Record<string, unknown>[] = [];
    const server = Bun.serve({
      port: 0,
      async fetch(request) {
        const body = (await request.json()) as Record<string, unknown>;
        const serialized = JSON.stringify(body);
        let content: string;
        if (moment(serialized) === "prepare") {
          content = JSON.stringify({
            verdict: "pass",
            voice: "",
            instructions: "",
            entryIds: [],
            emotion: "calm",
          });
        } else if (serialized.includes("Twin: act as the user")) {
          twinDelegateRequests.push(body);
          content = JSON.stringify(
            twinDelegateRequests.length === 1
              ? {
                  verdict: "revise",
                  voice: "Я просил один экран, переделай.",
                  instructions: "Переделай чекаут в один экран и верни мне результат.",
                  entryIds: [],
                  emotion: "angry",
                }
              : {
                  verdict: "pass",
                  voice: "Вот теперь один экран, отлично.",
                  instructions: "",
                  entryIds: [],
                  emotion: "pleased",
                },
          );
        } else if (serialized.includes("Twin: learn from user evidence")) {
          content = JSON.stringify({ candidates: [] });
        } else if (serialized.includes("Сделай чекаут")) {
          chatRequests.push(body);
          content =
            chatRequests.length === 1
              ? "Собрал демо на пять шагов."
              : "Переделал в один экран как ты просил.";
        } else {
          content = "Чекаут в один экран";
        }
        return new Response(
          `data: ${JSON.stringify({ choices: [{ delta: { content }, finish_reason: "stop" }], usage: { prompt_tokens: 80, completion_tokens: 20 } })}\n\ndata: [DONE]\n\n`,
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    await Bun.write(
      join(cwd, "flecten.config.json"),
      JSON.stringify({
        useDefaults: false,
        conversation: { enabled: conversationEnabled },
        provider: "test",
        model: "test",
        catalog: { autoRefresh: false },
        skills: { sources: [] },
        checkpoints: { shell: false },
        providers: {
          test: {
            protocol: "openai-chat",
            baseUrl: server.url.href,
            models: { test: { context: 128000, output: 8192 } },
          },
        },
      }),
    );
    const app = await createAppService(cwd);
    cleanup.push(async () => {
      await app.dispose();
      server.stop(true);
      await rm(cwd, { recursive: true, force: true });
    });
    await app.twin.configure({ enabled: true });
    await app.twin.teach({
      summary: "Single screen checkout",
      content: "Always keep checkout on one screen.",
      appliesWhen: "Building checkout",
      path: "checkout.svelte",
      reaction: "anger",
      strength: 3,
      voice: "Один экран и точка.",
    });

    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const sessionId = `s_orig_${conversationEnabled ? "conv" : "single"}`;
    await app.session.send({ type: "run", sessionId, prompt: "Сделай чекаут" });

    for (let i = 0; i < 200; i++) {
      if (
        events.filter((e) => e.type === "session.finished").length >= 2 &&
        events.some((e) => e.type === "twin.activity" && e.activity.state === "pass")
      )
        break;
      await new Promise((r) => setTimeout(r, 10));
    }
    await app.session.flush(sessionId);

    expect(twinDelegateRequests).toHaveLength(2);
    expect(chatRequests).toHaveLength(2);

    // Every session.started event belongs to the original session; no orphan session is spawned.
    const started = events.filter((e) => e.type === "session.started");
    expect(started).toHaveLength(2);
    expect(started.every((e) => e.sessionId === sessionId)).toBe(true);
    expect(started[1]?.type === "session.started" && started[1].actor).toBe("twin");

    // Stored session list contains only the original session, with both Twin activity and Twin message.
    const storedSessions = await app.listSessions();
    expect(storedSessions.map((s) => s.id)).toEqual([sessionId]);
    const storedEvents = await app.readSession(sessionId);
    expect(
      storedEvents.some((e) => e.type === "twin.activity" && e.activity.state === "revise"),
    ).toBe(true);
    expect(storedEvents.some((e) => e.type === "session.started" && e.actor === "twin")).toBe(true);

    // The revision turn preserves the original conversation history.
    const secondChat = JSON.stringify(chatRequests[1]);
    expect(secondChat).toContain("Сделай чекаут");
    expect(secondChat).toContain("Собрал демо на пять шагов.");
    expect(secondChat).toContain("Я просил один экран, переделай.");

    // Twin sees the assistant's final message exactly once (no duplication across result/evidence)
    // and receives first-person identity instructions.
    const twinPayload = JSON.stringify(twinDelegateRequests[0]);
    expect(twinPayload.split("Собрал демо на пять шагов.").length - 1).toBe(1);
    expect(twinPayload).toContain("NEVER refer to");
  },
);

test.each([
  ["conversation", true],
  ["single-session", false],
] as const)(
  "stopping a %s session during a Twin review cancels Twin and reports twin.running=false",
  async (_label, conversationEnabled) => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-twin-stop-"));
    const twinStarted = Promise.withResolvers<void>();
    const server = Bun.serve({
      port: 0,
      async fetch(request) {
        const body = (await request.json()) as Record<string, unknown>;
        const serialized = JSON.stringify(body);
        if (moment(serialized) === "final") {
          twinStarted.resolve();
          await new Promise<void>((resolve) => {
            request.signal.addEventListener("abort", () => resolve(), { once: true });
          });
          return new Response("", { status: 499 });
        }
        const content = serialized.includes("Twin: learn from user evidence")
          ? JSON.stringify({ candidates: [] })
          : moment(serialized) === "prepare"
            ? JSON.stringify({
                verdict: "pass",
                voice: "",
                instructions: "",
                entryIds: [],
                emotion: "calm",
              })
            : "Готово.";
        return new Response(
          `data: ${JSON.stringify({ choices: [{ delta: { content }, finish_reason: "stop" }], usage: { prompt_tokens: 40, completion_tokens: 10 } })}\n\ndata: [DONE]\n\n`,
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    await Bun.write(
      join(cwd, "flecten.config.json"),
      JSON.stringify({
        useDefaults: false,
        conversation: { enabled: conversationEnabled },
        provider: "test",
        model: "test",
        catalog: { autoRefresh: false },
        skills: { sources: [] },
        checkpoints: { shell: false },
        providers: {
          test: {
            protocol: "openai-chat",
            baseUrl: server.url.href,
            models: { test: { context: 128000, output: 8192 } },
          },
        },
      }),
    );
    const app = await createAppService(cwd);
    cleanup.push(async () => {
      await app.dispose();
      server.stop(true);
      await rm(cwd, { recursive: true, force: true });
    });
    await app.twin.configure({ enabled: true });
    await app.twin.teach({
      summary: "Keep replies concise",
      content: "Keep replies short and direct.",
      appliesWhen: "Always",
      path: "chat",
      reaction: "like",
      strength: 2,
      voice: "Коротко и по делу.",
    });

    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const sessionId = `s_stop_twin_${conversationEnabled ? "conv" : "single"}`;
    await app.session.send({ type: "run", sessionId, prompt: "Сделай задачу" });
    await twinStarted.promise;

    const beforeStop = (await app.session.send({ type: "status", sessionId })) as {
      twin?: { running?: boolean };
    };
    expect(beforeStop.twin?.running).toBe(true);

    await app.session.send({ type: "stop", sessionId, mode: "graceful" });
    const afterStop = (await app.session.send({ type: "status", sessionId })) as {
      twin?: { running?: boolean };
    };
    expect(afterStop.twin?.running).toBe(false);
    expect(events.some((e) => e.type === "twin.activity" && e.activity.state === "cancelled")).toBe(
      true,
    );
  },
);

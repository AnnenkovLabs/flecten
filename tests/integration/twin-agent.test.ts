import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createAppService } from "../../src/app/service";
import type { Event } from "../../src/core/types";
import { detectSandbox } from "../../src/security/os-sandbox";

const cleanup: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const task of cleanup.splice(0)) await task();
});

type Delta = Record<string, unknown>;
const reply = (delta: Delta, reason: string): Response =>
  new Response(
    `data: ${JSON.stringify({ choices: [{ delta, finish_reason: reason }], usage: { prompt_tokens: 50, completion_tokens: 10 } })}\n\ndata: [DONE]\n\n`,
    { headers: { "content-type": "text/event-stream" } },
  );
const say = (content: string) => reply({ content }, "stop");
const use = (name: string, args: object) =>
  reply(
    {
      tool_calls: [
        {
          index: 0,
          id: `call-${crypto.randomUUID()}`,
          function: { name, arguments: JSON.stringify(args) },
        },
      ],
    },
    "tool_calls",
  );

/** A chat whose agent writes one file, watched by a Twin that runs on a model of its own. */
async function watched(twinReply: (body: string, turn: number) => Response) {
  const cwd = await mkdtemp(join(tmpdir(), "twin-agent-"));
  const models: string[] = [];
  let agentTurn = 0;
  let twinTurn = 0;
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const body = await request.text();
      const { model } = JSON.parse(body) as { model: string };
      if (body.includes("Twin: learn from user evidence"))
        return say(JSON.stringify({ candidates: [] }));
      if (body.includes("Twin: act as the user")) {
        models.push(model);
        if (model === "broken") return new Response("upstream failed", { status: 400 });
        return twinReply(body, twinTurn++);
      }
      agentTurn += 1;
      return agentTurn === 1
        ? use("write", { path: "menu.css", content: "gap: 13px;\n" })
        : say("Меню готово, отступы выверены.");
    },
  });
  const model = { context: 128000, output: 8192 };
  await Bun.write(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      conversation: { enabled: false },
      provider: "test",
      model: "main",
      twin: { model: { provider: "test", model: "broken" } },
      catalog: { autoRefresh: false },
      skills: { sources: [] },
      checkpoints: { shell: false },
      providers: {
        test: {
          protocol: "openai-chat",
          baseUrl: server.url.href,
          models: { main: model, broken: model },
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
  const events: Event[] = [];
  app.session.subscribe((event) => events.push(event));
  await app.session.send({ type: "run", sessionId: "s_watched", prompt: "Сделай меню" });
  const verdict = async () => {
    const deadline = Date.now() + 10_000;
    for (;;) {
      const done = events.find(
        (event) =>
          event.type === "twin.activity" &&
          !["running", "cancelled"].includes(event.activity.state),
      );
      if (done?.type === "twin.activity") return done.activity;
      if (Date.now() > deadline) throw new Error("Twin never answered");
      await Bun.sleep(10);
    }
  };
  return { cwd, app, models, verdict };
}

const decision = (voice: string) =>
  JSON.stringify({ verdict: "pass", voice, instructions: "", entryIds: [], emotion: "calm" });

test.if(detectSandbox().kind !== "none")(
  "Twin finds what the agent really did in the trajectory, on the chat's model when its own fails",
  async () => {
    const seen: string[] = [];
    const h = await watched((body, turn) => {
      seen.push(body);
      const trajectory = body.split("- Trajectory: ")[1]?.split("\\n")[0] ?? "missing";
      return turn === 0
        ? use("bash", {
            command: `grep -o 'gap: [0-9]*px' '${trajectory}' | head -1; cat menu.css; echo x > menu.css`,
          })
        : say(decision("Вижу 13px."));
    });
    expect(await h.verdict()).toMatchObject({ phase: "final", state: "pass", model: "main" });
    expect(h.models[0]).toBe("broken");
    expect(h.models.slice(1).every((model) => model === "main")).toBe(true);
    // The wake message points at the work. The work itself came through Twin's own command.
    expect(seen[0]).not.toContain("gap: 13px");
    expect(seen[1]?.split("gap: 13px").length).toBeGreaterThan(2);
    expect(await Bun.file(join(h.cwd, "menu.css")).text()).toBe("gap: 13px;\n");
  },
  30_000,
);

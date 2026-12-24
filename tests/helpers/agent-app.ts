// The app as the sidecar assembles it, driven by a model that follows a script.
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { type AppService, createAppService } from "../../src/app/service";
import type { Event } from "../../src/core/types";
import { pause, tempRepo } from "./review";

export type Step = { tool: string; args: unknown } | { say: string };

export function fakeAgent() {
  const dirs: string[] = [];
  const saved: Record<string, string | undefined> = {};
  let server: ReturnType<typeof Bun.serve>;
  let seen: Event[] = [];
  const fake = {
    /** What the fake model does next, one step for each request of the chat. */
    script: [] as Step[],
    /** Everything sent back to the model, to read what tools answered. */
    heard: "",
    /** All messages of the last request of the chat. */
    history: "",
    /** The system prompt of the last request of the chat. */
    instructions: "",
    dirs,

    async setUp(): Promise<void> {
      const home = await mkdtemp(join(tmpdir(), "flecten-agent-home-"));
      dirs.push(home);
      for (const name of ["FLECTEN_SANDBOX_HOME", "FLECTEN_CONFIG"])
        saved[name] = process.env[name];
      process.env.FLECTEN_SANDBOX_HOME = home;
      process.env.FLECTEN_CONFIG = join(home, "config.json");
      fake.script = [];
      fake.heard = "";
      let calls = 0;
      server = Bun.serve({
        port: 0,
        hostname: "127.0.0.1",
        async fetch(request) {
          const body = (await request.json()) as {
            tools?: unknown[];
            messages: { content: string }[];
          };
          // Titles and summaries are asked without tools and take no step of the chat.
          const step: Step = (body.tools?.length ? fake.script.shift() : undefined) ?? {
            say: "<summary>Done.</summary>",
          };
          if (body.tools?.length) {
            fake.heard += JSON.stringify(body.messages.at(-1));
            fake.history = JSON.stringify(body.messages.slice(1));
            fake.instructions = String(body.messages[0]?.content);
          }
          calls += 1;
          const delta =
            "say" in step
              ? { content: step.say }
              : {
                  tool_calls: [
                    {
                      index: 0,
                      id: `call_${calls}`,
                      type: "function",
                      function: { name: step.tool, arguments: JSON.stringify(step.args) },
                    },
                  ],
                };
          const chunks = [
            { choices: [{ delta }] },
            { choices: [{ delta: {}, finish_reason: "say" in step ? "stop" : "tool_calls" }] },
          ];
          return new Response(
            `${chunks.map((chunk) => `data: ${JSON.stringify(chunk)}\n\n`).join("")}data: [DONE]\n\n`,
            { headers: { "content-type": "text/event-stream" } },
          );
        },
      });
    },

    async tearDown(): Promise<void> {
      server.stop(true);
      for (const [name, value] of Object.entries(saved)) {
        if (value === undefined) delete process.env[name];
        else process.env[name] = value;
      }
      await Promise.all(
        dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true, maxRetries: 5 })),
      );
    },

    async project(): Promise<string> {
      const repo = await tempRepo({ "README.md": "hello\n" });
      dirs.push(repo);
      await writeFile(
        process.env.FLECTEN_CONFIG as string,
        JSON.stringify({
          useDefaults: false,
          conversation: { enabled: false },
          catalog: { autoRefresh: false },
          provider: "fake",
          model: "fake-1",
          providers: {
            fake: {
              protocol: "openai-chat",
              baseUrl: `http://127.0.0.1:${server.port}/v1`,
              models: { "fake-1": { name: "Fake" } },
            },
          },
          permissions: { read: "allow", write: "allow", shell: "allow", rules: [] },
        }),
      );
      return repo;
    },

    /** Tools reach the same handlers the window uses. */
    async start(cwd: string) {
      const app: AppService = await createAppService(cwd);
      const handlers = createHandlers(app, () => {});
      app.agentHost.attach({
        command: async (type, args) => handlers[type]({ ...args, type }),
        broadcast: () => {},
      });
      const events: Event[] = [];
      seen = events;
      app.session.subscribe((event) => events.push(event));
      const send = (type: keyof typeof handlers, input: Record<string, unknown>) =>
        Promise.resolve(handlers[type]({ ...input, type }));
      return { app, events, send };
    },

    async until(done: () => boolean): Promise<void> {
      const deadline = Date.now() + 30_000;
      while (!done()) {
        if (Date.now() > deadline)
          throw new Error(
            `Timed out. ${JSON.stringify(seen.filter((e) => e.type === "error" || e.type === "session.finished"))} ${fake.heard}`,
          );
        await pause(20);
      }
    },
  };
  return fake;
}

export const finished = (events: readonly Event[]) =>
  events.filter((event) => event.type === "session.finished").length;

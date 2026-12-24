import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { defaultConfig } from "../../src/config/defaults";
import type { Event } from "../../src/core/types";

const scene = "A table scene.\n\n```js\nplaceCube();\n```\n\n```js\nignored();\n```";
const reply = [
  { choices: [{ index: 0, delta: { content: scene }, finish_reason: null }] },
  {
    choices: [{ index: 0, delta: {}, finish_reason: "stop" }],
    usage: { prompt_tokens: 12, completion_tokens: 4 },
  },
]
  .map(
    (chunk) =>
      `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", ...chunk })}\n\n`,
  )
  .concat("data: [DONE]\n\n")
  .join("");

test("builds a VR scene in one tool-free request and records its usage in the chat", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-vr-scene-"));
  const requests: Record<string, unknown>[] = [];
  const server = Bun.serve({
    port: 0,
    async fetch(req) {
      requests.push((await req.json()) as Record<string, unknown>);
      return new Response(reply, { headers: { "content-type": "text/event-stream" } });
    },
  });
  await Bun.write(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      ...defaultConfig(),
      provider: "helper",
      model: "main-model",
      providers: {
        helper: {
          name: "Helper",
          protocol: "openai-chat",
          baseUrl: `http://127.0.0.1:${server.port}/v1`,
          apiKey: "helper-key",
          models: {
            "main-model": { name: "Main", context: 128_000, output: 4096 },
            "mini-model": { name: "Mini", context: 32_000, output: 1024, tools: false },
          },
        },
      },
      useDefaults: false,
      catalog: { autoRefresh: false },
      conversation: { enabled: false },
      vr: { scene: { provider: "helper", model: "mini-model" } },
    }),
  );
  const app = await createAppService(cwd, null);
  try {
    const handlers = createHandlers(app, () => undefined);
    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const sessionId = "s_vr_scene";
    expect(
      await handlers["vr.scene"]({
        type: "vr.scene",
        id: crypto.randomUUID(),
        sessionId,
        question: "Show a cube.",
        answer: "Here it is.",
        previous: { code: "oldCube();", error: "Unknown function." },
        language: "en-GB",
      }),
    ).toEqual({ scene: { code: "placeCube();" } });
    const prompt = await Bun.file(join(import.meta.dir, "../../prompts/vr-scene.md")).text();
    expect(requests).toHaveLength(1);
    expect(requests[0]).toMatchObject({
      model: "mini-model",
      max_tokens: 1024,
      messages: [
        { role: "system", content: prompt.trim() },
        {
          role: "user",
          content:
            "## The person said\n\nShow a cube.\n\n## You answered\n\nHere it is." +
            "\n\n## Your previous scene\n\n```js\noldCube();\n```\n\n## It failed with" +
            "\n\nUnknown function.\n\n## Language\n\nen-GB",
        },
      ],
    });
    expect(requests[0]?.tools).toBeUndefined();
    expect(events).toContainEqual(
      expect.objectContaining({
        type: "usage",
        purpose: "vr_scene",
        sessionId,
        model: "mini-model",
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        type: "task.budget",
        sessionId,
        budget: expect.objectContaining({
          spent: expect.objectContaining({ tokens: 16 }),
        }),
      }),
    );
  } finally {
    await app.dispose();
    server.stop(true);
    await rm(cwd, { recursive: true, force: true });
  }
});

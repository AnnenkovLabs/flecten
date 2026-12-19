import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createTwin } from "../../src/app/twin-factory";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";

test.each([true, false])(
  "Twin opens a screenshot itself and sees its pixels only on a model with vision (%s)",
  async (vision) => {
    const cwd = await mkdtemp(join(tmpdir(), "twin-vision-"));
    const requests: ModelRequest[] = [];
    const config = HarnessConfigSchema.parse({
      useDefaults: false,
      provider: "test",
      model: "test",
      providers: {
        test: {
          protocol: "openai-chat",
          baseUrl: "https://example.test/v1",
          models: { test: { modalities: { input: ["text", "image"] }, vision } },
        },
      },
    });
    const provider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream(request) {
        requests.push(structuredClone(request));
        if (requests.length === 1) {
          yield { type: "tool_call", id: "look", name: "read", args: { path: "page.png" } };
          yield { type: "usage", input: 10, output: 5, cached: 0 };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield {
          type: "text",
          delta: JSON.stringify({
            verdict: "pass",
            voice: "Один экран, как я и просил.",
            instructions: "",
            entryIds: [],
            emotion: "pleased",
          }),
        };
        yield { type: "usage", input: 10, output: 5, cached: 0 };
        yield { type: "done", reason: "end" };
      },
    };
    const twin = await createTwin(cwd, { config: () => config, provider: () => provider });
    try {
      await twin.configure({ enabled: true });
      const pixels =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=";
      await Bun.write(join(cwd, "page.png"), Buffer.from(pixels, "base64"));
      await twin.delegate(
        { phase: "final", userMessages: ["Один экран"], task: "Checkout", directive: "" },
        new AbortController().signal,
      );
      const messages = requests[1]?.messages ?? [];
      const images = messages.flatMap((message) =>
        "images" in message ? (message.images ?? []) : [],
      );
      expect(images).toHaveLength(vision ? 1 : 0);
      expect(messages.map((message) => message.content).join("\n")).not.toContain(pixels);
    } finally {
      await twin.dispose();
      await rm(cwd, { recursive: true, force: true });
    }
  },
);

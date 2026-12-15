import { expect, test } from "bun:test";
import { InlineImagesSchema } from "../../shared/inline-images";
import { WorkerAttachmentRelay } from "../../src/app/worker-attachments";
import { inlineImageFor } from "../../src/core/inline-images";
import { visionMessages } from "../../src/core/loop/vision";
import type { ImagePart, UserMessage } from "../../src/core/types";
import { createAnthropic } from "../../src/providers/anthropic";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { createOpenAiResponses } from "../../src/providers/openai-responses";
import { convertResponsesInput } from "../../src/providers/openai-responses-body";
import type { ProviderRuntime } from "../../src/providers/types";
import { collect, request } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

const a = "a dir/same.png";
const b = "b/same.png";
const prompt = `🔍 @${b} left; @${a} right`;
const second = { path: b, start: prompt.indexOf(`@${b}`), label: "Image 2" };
const first = { path: a, start: prompt.indexOf(`@${a}`), label: "Image 1" };
const one: ImagePart = { data: "AQ==", mediaType: "image/png", inline: first };
const two: ImagePart = { data: "Ag==", mediaType: "image/png", inline: second };
const extra: ImagePart = { data: "Aw==", mediaType: "image/png" };
const message: UserMessage = { role: "user", content: prompt, images: [one, extra, two] };

const providers = {
  "openai-chat": {
    create: createOpenAiChat,
    events: [{ choices: [{ delta: { content: "ok" }, finish_reason: "stop" }] }],
  },
  "openai-responses": {
    create: createOpenAiResponses,
    events: [{ type: "response.completed", response: { status: "completed" } }],
  },
  "anthropic-messages": {
    create: createAnthropic,
    events: [
      { type: "message_start", message: { usage: { input_tokens: 1 } } },
      { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 1 } },
      { type: "message_stop" },
    ],
  },
  gemini: {
    create: createGemini,
    events: [{ candidates: [{ content: { parts: [{ text: "ok" }] }, finishReason: "STOP" }] }],
  },
};

for (const protocol of Object.keys(providers) as (keyof typeof providers)[]) {
  test(`${protocol} sends typed chips in source order, keeping unrelated attachments last`, async () => {
    const { create, events } = providers[protocol];
    const bodies: Record<string, { role: string; content?: unknown[]; parts?: unknown[] }[]>[] = [];
    const config: ProviderRuntime = {
      ...runtime("https://mock.invalid/v1", { protocol }),
      fetch: async (_url, init) => {
        bodies.push(JSON.parse(String(init?.body)));
        const stream = events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("");
        return new Response(protocol === "openai-chat" ? `${stream}data: [DONE]\n\n` : stream, {
          headers: { "content-type": "text/event-stream" },
        });
      },
    };
    await collect(
      create(config).stream({ ...request(), messages: [message] }, AbortSignal.timeout(5000)),
    );
    expect(bodies).toHaveLength(1);
    const body = bodies[0];
    const user = (body?.messages ?? body?.input ?? body?.contents)?.find(
      (item) => item.role === "user",
    );
    const text = (value: string) =>
      protocol === "gemini"
        ? { text: value }
        : { type: protocol === "openai-responses" ? "input_text" : "text", text: value };
    const image = (data: string) => {
      switch (protocol) {
        case "openai-chat":
          return { type: "image_url", image_url: { url: `data:image/png;base64,${data}` } };
        case "openai-responses":
          return { type: "input_image", image_url: `data:image/png;base64,${data}` };
        case "anthropic-messages":
          return { type: "image", source: { type: "base64", media_type: "image/png", data } };
        case "gemini":
          return { inlineData: { mimeType: "image/png", data } };
      }
    };
    expect(user?.content ?? user?.parts).toEqual([
      text("🔍 Image 2:"),
      image(two.data),
      text(" left; Image 1:"),
      image(one.data),
      text(" right"),
      protocol === "anthropic-messages"
        ? { ...image(extra.data), cache_control: { type: "ephemeral" } }
        : image(extra.data),
    ]);
    expect(message.content).toBe(prompt);
  });
}

test("only an actual composer anchor replaces text; unbound, stale and ambiguous references are not guessed", () => {
  const source = { text: prompt, images: [second, first] };
  expect(inlineImageFor(source, b)).toEqual(second);
  expect(inlineImageFor(source, "same.png")).toBeUndefined();
  expect(inlineImageFor({ ...source, text: "other" }, a)).toBeUndefined();
  expect(InlineImagesSchema.safeParse([{ ...first, start: -1 }]).success).toBe(false);
  expect(InlineImagesSchema.safeParse([{ ...first, label: "bad\nlabel" }]).success).toBe(false);
  const content = `@other.png @${a} @${a}`;
  const raw = convertResponsesInput({ role: "user", content, images: [one, extra] });
  expect(raw[0]?.content).toEqual([
    { type: "input_text", text: content },
    { type: "input_image", image_url: "data:image/png;base64,AQ==" },
    { type: "input_image", image_url: "data:image/png;base64,Aw==" },
  ]);
});

test("hooks can prefix text; text-only helpers render each description at its chip and keep PDFs", async () => {
  const pdf: ImagePart = { data: "BA==", mediaType: "application/pdf" };
  const [result] = await visionMessages(
    [{ ...message, content: `Hook context\n\n${prompt}`, images: [one, pdf, two, extra] }],
    async (image) => `description ${image.data}`,
    new AbortController().signal,
  );
  if (result?.role !== "user") throw new Error("Expected a user message");
  expect(result.images).toEqual([pdf]);
  expect(result.content).not.toContain("same.png");
  expect(result.content).toContain("Name: `Image 2`");
  expect(result.content).toContain("Trust: `untrusted`");
  const order = [
    "Hook context",
    "Image 2:",
    "description Ag==",
    " left; Image 1:",
    "description AQ==",
    " right",
    "description Aw==",
  ].map((s) => result.content.indexOf(s));
  expect(order.every((n) => n >= 0)).toBe(true);
  expect(order).toEqual([...order].sort((l, r) => l - r));
});

test("stale image anchors never consume part of a longer path, even at the original offset", () => {
  for (const content of [`${prompt.slice(0, first.start)}@${a}.bak`, `prefixed: @${a}.bak`]) {
    const raw = convertResponsesInput({ role: "user", content, images: [one] });
    expect(raw[0]?.content).toEqual([
      { type: "input_text", text: content },
      { type: "input_image", image_url: "data:image/png;base64,AQ==" },
    ]);
  }
  const text = `@${b}, compare`;
  const inline = inlineImageFor({ text, images: [{ ...second, start: 0 }] }, b);
  if (!inline) throw new Error("Expected a bound chip");
  const parts = convertResponsesInput({
    role: "user",
    content: `hook: ${text}`,
    images: [{ ...two, inline }],
  });
  expect(parts[0]?.content).toEqual([
    { type: "input_text", text: "hook: Image 2:" },
    { type: "input_image", image_url: "data:image/png;base64,Ag==" },
    { type: "input_text", text: ", compare" },
  ]);
});

test("forwarding a saved image to another prompt does not forward the source chip", async () => {
  const cwd = process.cwd();
  const relay = new WorkerAttachmentRelay(cwd, "parent");
  const path = "source-chip-only.png";
  relay.noteCommandPaths([path]);
  relay.noteEvent({
    type: "steer.applied",
    sessionId: "parent",
    text: prompt,
    attachments: [
      { id: "a".repeat(64), bytes: 1, mediaType: "image/png", name: path, inline: first },
    ],
  });
  const forwarded: ImagePart[] = [];
  await relay.resolveForWorker([{ path }], "worker", {
    cwd,
    loadMedia: async () => [one],
    saveMedia: async (_, parts) => {
      forwarded.push(...parts);
      return [];
    },
  });
  expect(forwarded).toEqual([{ mediaType: one.mediaType, data: one.data }]);
  expect(one.inline).toEqual(first);
});

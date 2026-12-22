import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import { imageDialectOf, imageServiceMeta } from "../../shared/image-generation";
import { gemini } from "../../src/images/adapters/gemini";
import { openAiChat } from "../../src/images/adapters/openai-chat";
import { openAiImages } from "../../src/images/adapters/openai-images";
import { openAiResponses } from "../../src/images/adapters/openai-responses";
import { frameSize } from "../../src/images/frame";
import { createImageContext } from "../../src/images/http";
import { whiteMask } from "../../src/images/mask";
import type { ImageInput, ImageRequest, ImageService, ImageStep } from "../../src/images/types";
import { decodeEncodedImage, encodePng } from "../../src/providers/image-codec";

const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const pngBytes = Buffer.from(PNG, "base64");
const picture = { bytes: pngBytes, mediaType: "image/png" };
const input: ImageInput = { ...picture, name: "picture.png" };
const dataUri = `data:image/png;base64,${PNG}`;
const request: ImageRequest = {
  model: "picture-model",
  prompt: "Paint a garden",
  count: 1,
  images: [],
};

interface RecordedRequest {
  method: string;
  path: string;
  headers: Headers;
  body: unknown;
}

let server: Bun.Server<undefined>;
let baseUrl: string;
let reply: (request: RecordedRequest) => Response;
const requests: RecordedRequest[] = [];

beforeAll(() => {
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(incoming) {
      const multipart = incoming.headers.get("content-type")?.startsWith("multipart/form-data");
      const recorded = {
        method: incoming.method,
        path: new URL(incoming.url).pathname,
        headers: incoming.headers,
        body: incoming.body
          ? multipart
            ? await incoming.formData()
            : await incoming.json()
          : undefined,
      };
      requests.push(recorded);
      return reply(recorded);
    },
  });
  baseUrl = server.url.origin;
});

afterAll(async () => {
  await server.stop(true);
});

beforeEach(() => {
  requests.length = 0;
  reply = () => Response.json({ data: [{ b64_json: PNG }] });
});

function service(id = "openai", overrides: Partial<ImageService> = {}): ImageService {
  const meta = imageServiceMeta(id);
  return {
    id,
    name: meta?.name ?? id,
    protocol: meta?.protocol ?? "openai-images",
    dialect: imageDialectOf(id),
    baseUrl,
    apiKey: "test-key",
    headers: {},
    timeoutMs: 5_000,
    ...overrides,
  };
}

function context(steps: ImageStep[] = []) {
  return createImageContext({
    signal: AbortSignal.timeout(5_000),
    networkProblem: () => undefined,
    report: (step) => steps.push(step),
  });
}

function stream(...events: Record<string, unknown>[]): Response {
  return new Response(events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join(""), {
    headers: { "content-type": "text/event-stream; charset=utf-8" },
  });
}

test("frameSize rounds dimensions and respects the 4K area", () => {
  expect(frameSize("1:1", "1K")).toEqual({ width: 1024, height: 1024 });
  expect(frameSize("1:1", "4K")).toEqual({ width: 2880, height: 2880 });
  expect(frameSize("16:9", "4K")).toEqual({ width: 3840, height: 2160 });
});

test("whiteMask makes a transparent pixel white and an opaque pixel black", () => {
  const mask = whiteMask({
    ...input,
    bytes: encodePng({ width: 2, height: 1, data: Uint8Array.of(1, 2, 3, 0, 4, 5, 6, 255) }),
  });
  expect(decodeEncodedImage(mask.bytes, mask.mediaType)).toEqual({
    width: 2,
    height: 1,
    data: Uint8Array.of(255, 255, 255, 255, 0, 0, 0, 255),
  });
});

test("OpenAI Images reports a partial preview and returns the final picture", async () => {
  reply = () =>
    stream(
      { type: "image_generation.partial_image", b64_json: PNG },
      { type: "image_generation.completed", b64_json: PNG },
    );
  const steps: ImageStep[] = [];
  expect(await openAiImages(request, service(), context(steps))).toEqual({
    images: [picture],
    notes: [],
  });
  expect(steps).toContainEqual({ index: 0, stage: "drawing", preview: pngBytes });
  expect(requests[0]).toMatchObject({
    method: "POST",
    path: "/images/generations",
    body: { stream: true, partial_images: 2 },
  });
});

test("OpenAI Images sends a multipart edit with an image and a mask", async () => {
  const mask = { ...input, name: "mask.png" };
  expect(await openAiImages({ ...request, images: [input], mask }, service(), context())).toEqual({
    images: [picture],
    notes: [],
  });
  expect(requests[0]?.path).toBe("/images/edits");
  const form = requests[0]?.body;
  expect(form).toBeInstanceOf(FormData);
  if (!(form instanceof FormData)) throw new Error("Expected multipart form data");
  expect(form.get("model")).toBe(request.model);
  for (const [field, name] of [
    ["image", input.name],
    ["mask", mask.name],
  ] as const) {
    const file = form.get(field);
    expect(file).toBeInstanceOf(File);
    if (!(file instanceof File)) throw new Error(`Expected ${field} file`);
    expect(file.name).toBe(name);
    expect(Buffer.from(await file.arrayBuffer())).toEqual(pngBytes);
  }
});

test("xAI sends a JSON edit with an image", async () => {
  await openAiImages({ ...request, resolution: "1K", images: [input] }, service("xai"), context());
  expect(requests[0]).toMatchObject({
    path: "/images/edits",
    body: { image: { url: dataUri, type: "image_url" }, resolution: "1k" },
  });
});

test("OpenAI Images classifies a moderation_blocked 400 as moderation", async () => {
  reply = () =>
    Response.json(
      { error: { code: "moderation_blocked", message: "Prompt refused" } },
      { status: 400 },
    );
  await expect(openAiImages(request, service(), context())).rejects.toMatchObject({
    kind: "moderation",
    message: "OpenAI answered 400: Prompt refused",
  });
});

test("OpenAI Images downloads the picture URL without authorization", async () => {
  reply = ({ path }) =>
    path === "/picture.png"
      ? new Response(Uint8Array.from(pngBytes), { headers: { "content-type": "image/png" } })
      : Response.json({ data: [{ url: `${baseUrl}/picture.png` }] });
  const customService = service("openai", { headers: { Authorization: "Bearer custom-key" } });
  expect(await openAiImages(request, customService, context())).toEqual({
    images: [picture],
    notes: [],
  });
  expect(requests[0]?.headers.get("authorization")).toBe("Bearer custom-key");
  expect(requests[1]).toMatchObject({ method: "GET", path: "/picture.png" });
  expect(requests[1]?.headers.get("authorization")).toBeNull();
});

test("OpenAI Responses returns the result and revised prompt", async () => {
  reply = () =>
    stream({
      type: "response.output_item.done",
      item: {
        type: "image_generation_call",
        status: "completed",
        result: PNG,
        revised_prompt: "Paint a sunny garden",
      },
    });
  expect(
    await openAiResponses(request, service("openai", { chatModel: "chat-model" }), context()),
  ).toEqual({
    images: [{ ...picture, revisedPrompt: "Paint a sunny garden" }],
    notes: [],
  });
  expect(requests[0]).toMatchObject({ path: "/responses", body: { model: "chat-model" } });
});

test("OpenAI Chat returns the data URL picture", async () => {
  reply = () =>
    Response.json({ choices: [{ message: { images: [{ image_url: { url: dataUri } }] } }] });
  expect(await openAiChat(request, service(), context())).toEqual({ images: [picture], notes: [] });
  expect(requests[0]).toMatchObject({
    path: "/chat/completions",
    body: { modalities: ["image", "text"] },
  });
});

test("Gemini returns the last non-thought picture and classifies IMAGE_SAFETY as moderation", async () => {
  reply = () =>
    Response.json({
      candidates: [
        {
          content: {
            parts: [
              { inlineData: { mimeType: "image/png", data: "earlier" } },
              { inlineData: { mimeType: "image/png", data: PNG } },
              { thought: true, inlineData: { mimeType: "image/png", data: "thought" } },
            ],
          },
        },
      ],
    });
  expect(await gemini(request, service("google"), context())).toEqual({
    images: [picture],
    notes: [],
  });
  expect(requests[0]?.headers.get("x-goog-api-key")).toBe("test-key");
  reply = () => Response.json({ candidates: [{ finishReason: "IMAGE_SAFETY" }] });
  await expect(gemini(request, service("google"), context())).rejects.toMatchObject({
    kind: "moderation",
    message: "Google Gemini refused the request (IMAGE_SAFETY)",
  });
});

test("OpenAI Images returns one picture and one note when one of two requests fails", async () => {
  reply = () =>
    requests.length === 1
      ? Response.json({ data: [{ b64_json: PNG }] })
      : Response.json({ error: { message: "Generation failed" } }, { status: 500 });
  expect(await openAiImages({ ...request, count: 2 }, service(), context())).toEqual({
    images: [picture],
    notes: ["One picture failed: OpenAI answered 500: Generation failed"],
  });
  expect(requests).toHaveLength(2);
});

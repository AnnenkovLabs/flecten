import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import { type ImageProtocol, imageDialectOf } from "../../shared/image-generation";
import { automatic1111 } from "../../src/images/adapters/automatic1111";
import { blackForestLabs } from "../../src/images/adapters/black-forest-labs";
import { comfyui } from "../../src/images/adapters/comfyui";
import { comfyGraph } from "../../src/images/adapters/comfyui-graph";
import { dashscope } from "../../src/images/adapters/dashscope";
import { fal } from "../../src/images/adapters/fal";
import { ideogram } from "../../src/images/adapters/ideogram";
import { replicate } from "../../src/images/adapters/replicate";
import { stability } from "../../src/images/adapters/stability";
import { generateImages } from "../../src/images/generate";
import { createImageContext } from "../../src/images/http";
import { listImageModels } from "../../src/images/models";
import type { ImageRequest, ImageService, ImageStep } from "../../src/images/types";

const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a6/8AAAAASUVORK5CYII=";
const bytes = Buffer.from(PNG, "base64");
const picture = { bytes, mediaType: "image/png" };
const request: ImageRequest = {
  prompt: "A snow-covered mountain",
  model: "default",
  count: 1,
  images: [],
};
const requests: Array<{ url: string; method: string; headers: Headers; body: unknown }> = [];
let server: ReturnType<typeof Bun.serve>;
let route: (path: string, req: Request) => Response | Promise<Response>;

beforeAll(() => {
  server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(req) {
      const headers = new Headers(req.headers);
      const body =
        headers.get("content-type") === "application/json" ? await req.json() : undefined;
      requests.push({ url: req.url, method: req.method, headers, body });
      const { pathname } = new URL(req.url);
      if (pathname === "/picture.png") return new Response(new Uint8Array(bytes));
      return route(pathname, req);
    },
  });
});
beforeEach(() => {
  requests.length = 0;
  route = missing;
});
afterAll(async () => {
  await server.stop(true);
});

function missing(): Response {
  return new Response(null, { status: 404 });
}

function url(path: string): string {
  return new URL(path, server.url).href;
}

function service(protocol: ImageProtocol, name: string = protocol): ImageService {
  return {
    id: protocol,
    name,
    protocol,
    dialect: imageDialectOf(protocol),
    baseUrl: server.url.origin,
    apiKey: "test-key",
    headers: {},
    timeoutMs: 4_500,
  };
}

function context(
  report: (step: ImageStep) => void = () => {},
  signal = AbortSignal.timeout(4_500),
) {
  return createImageContext({ networkProblem: () => undefined, report, signal });
}

test("Black Forest Labs reports queued and generating progress and downloads the picture", async () => {
  const steps: ImageStep[] = [];
  const statuses = [
    { status: "Pending" },
    { status: "Generating", progress: 65 },
    { status: "Ready", result: { sample: url("/picture.png") } },
  ];
  route = (path) => {
    if (path === "/flux-3-image")
      return Response.json({ id: "bfl", polling_url: url("/bfl/status") });
    if (path === "/bfl/status") return Response.json(statuses.shift());
    return missing();
  };

  const outcome = await blackForestLabs(
    { ...request, model: "flux-3-image", aspectRatio: "3:2", resolution: "2K" },
    service("black-forest-labs"),
    context((step) => steps.push(step)),
  );
  expect(outcome).toEqual({ images: [picture], notes: [] });
  expect(steps).toEqual([
    { index: 0, stage: "queued" },
    { index: 0, stage: "drawing", progress: 0.65 },
  ]);
  expect(requests.map((req) => req.headers.get("x-key"))).toEqual([
    "test-key",
    "test-key",
    "test-key",
    "test-key",
    null,
  ]);
  expect(requests[0]?.body).toEqual({
    prompt: request.prompt,
    aspect_ratio: "3:2",
    resolution: "2k",
  });
});

test("Black Forest Labs returns its content moderation reasons", async () => {
  route = (path) =>
    path === "/default"
      ? Response.json({ id: "bfl", polling_url: url("/bfl/status") })
      : Response.json({
          status: "Content Moderated",
          details: { "Moderation Reasons": ["reason one", "reason two"] },
        });
  await expect(
    blackForestLabs(request, service("black-forest-labs", "BFL"), context()),
  ).rejects.toMatchObject({
    kind: "moderation",
    message: "BFL: reason one, reason two",
  });
});

test("fal completes a job and calls its cancel URL when aborted during polling", async () => {
  const canceled = Promise.withResolvers<void>();
  const abort = new AbortController();
  let stopNextJob = false;
  const steps: ImageStep[] = [];
  route = (path) => {
    switch (path) {
      case "/fal-ai/flux/dev":
        return Response.json({
          request_id: "fal",
          status_url: url("/fal/status"),
          response_url: url("/fal/result"),
          cancel_url: url("/fal/cancel"),
        });
      case "/fal/status":
        return Response.json({ status: stopNextJob ? "IN_PROGRESS" : "COMPLETED" });
      case "/fal/result":
        return Response.json({ images: [{ url: url("/picture.png") }] });
      case "/fal/cancel":
        canceled.resolve();
        return Response.json({});
      default:
        return missing();
    }
  };
  const generation = { ...request, model: "fal-ai/flux/dev" };
  expect(await fal(generation, service("fal"), context())).toEqual({
    images: [picture],
    notes: [],
  });
  stopNextJob = true;
  await expect(
    fal(
      { ...generation, count: 2 },
      service("fal"),
      context((step) => {
        steps.push(step);
        if (step.index === 1) abort.abort();
      }, abort.signal),
    ),
  ).rejects.toMatchObject({ name: "AbortError" });
  expect(steps).toEqual([
    { index: 0, stage: "drawing" },
    { index: 1, stage: "drawing" },
  ]);
  await canceled.promise;
  const cancel = requests.find((req) => req.url === url("/fal/cancel"));
  expect(cancel?.method).toBe("PUT");
  expect(cancel?.headers.get("authorization")).toBe("Key test-key");
});

test("Replicate maps input images and count through the schema and notes unsupported quality", async () => {
  const inputImage = { ...picture, name: "input.png" };
  route = (path) => {
    switch (path) {
      case "/models/owner/model":
        return Response.json({
          latest_version: {
            openapi_schema: {
              components: {
                schemas: {
                  Input: {
                    properties: {
                      image_input: { type: "array" },
                      num_outputs: { type: "integer" },
                    },
                  },
                },
              },
            },
          },
        });
      case "/models/owner/model/predictions":
        return Response.json({
          id: "replicate",
          status: "starting",
          urls: { get: url("/replicate/status"), cancel: url("/replicate/cancel") },
        });
      case "/replicate/status":
        return Response.json({
          status: "succeeded",
          output: [url("/picture.png"), url("/picture.png")],
        });
      default:
        return missing();
    }
  };
  const result = await replicate(
    {
      ...request,
      model: "owner/model",
      count: 2,
      images: [inputImage, inputImage],
      quality: "high",
    },
    service("replicate", "Replicate"),
    context(),
  );
  expect(requests[1]?.body).toEqual({
    input: {
      prompt: request.prompt,
      image_input: [`data:image/png;base64,${PNG}`, `data:image/png;base64,${PNG}`],
      num_outputs: 2,
    },
  });
  expect(result).toEqual({ images: [picture, picture], notes: ["Replicate ignored quality."] });
});

test("Ideogram drops an unsafe picture and adds a note", async () => {
  route = (path) =>
    path === "/image/generate/default"
      ? Response.json({
          data: [
            { is_image_safe: false, url: url("/unsafe.png") },
            { is_image_safe: true, url: url("/picture.png") },
          ],
        })
      : missing();
  const result = await ideogram(
    { ...request, count: 2 },
    service("ideogram", "Ideogram"),
    context(),
  );
  expect(result).toEqual({ images: [picture], notes: ["One picture was refused by Ideogram."] });
  expect(requests.map((req) => new URL(req.url).pathname)).toEqual([
    "/image/generate/default",
    "/picture.png",
  ]);
});

test("DashScope reads the images in message content", async () => {
  route = (path) =>
    path === "/api/v1/services/aigc/multimodal-generation/generation"
      ? Response.json({
          output: {
            choices: [
              {
                message: {
                  content: [{ text: "Generated image" }, { image: url("/picture.png") }],
                },
              },
            ],
          },
        })
      : missing();
  const result = await dashscope(request, service("dashscope"), context());
  expect(result).toEqual({ images: [picture], notes: [] });
});

test("Stability treats CONTENT_FILTERED as moderation", async () => {
  route = async (path, req) => {
    if (path !== "/stable-image/generate/core") return missing();
    const form = await req.formData();
    expect(form.get("prompt")).toBe(request.prompt);
    expect(form.get("output_format")).toBe("png");
    return Response.json({ finish_reason: "CONTENT_FILTERED" });
  };
  await expect(
    stability({ ...request, model: "core" }, service("stability"), context()),
  ).rejects.toMatchObject({
    kind: "moderation",
    message: "stability: CONTENT_FILTERED",
  });
});

test("ComfyUI fills workflow placeholders and requires a prompt placeholder", () => {
  const input = {
    model: "model.ckpt",
    prompt: "mountain",
    width: 768,
    height: 512,
    seed: 42,
    images: ["ref.png"],
  };
  const workflow = JSON.stringify({
    "1": {
      class_type: "Node",
      inputs: {
        width: "{{width}}",
        nested: ["{{height}}", { seed: "{{seed}}", text: "A {{prompt}} with {{image}}" }],
        model: "{{model}}",
      },
    },
  });
  expect(comfyGraph({ ...input, workflow })).toEqual({
    "1": {
      class_type: "Node",
      inputs: {
        width: 768,
        nested: [512, { seed: 42, text: "A mountain with ref.png" }],
        model: "model.ckpt",
      },
    },
  });
  expect(() =>
    comfyGraph({ ...input, workflow: workflow.replace("{{prompt}}", "mountain") }),
  ).toThrow("Put {{prompt}} into the ComfyUI workflow where the prompt belongs");
});

test("ComfyUI runs the default graph and reads history with no WebSocket", async () => {
  route = (path) => {
    switch (path) {
      case "/prompt":
        return Response.json({ prompt_id: "comfy" });
      case "/history/comfy":
        return Response.json({
          comfy: {
            outputs: {
              preview: { images: [{ filename: "skip.png", subfolder: "", type: "temp" }] },
              final: {
                images: [{ filename: "image.png", subfolder: "generated", type: "output" }],
              },
            },
          },
        });
      case "/view":
        return new Response(new Uint8Array(bytes));
      default:
        return missing();
    }
  };
  const result = await comfyui(request, service("comfyui"), context());
  expect(result).toEqual({ images: [picture], notes: [] });
  expect(requests.map((req) => new URL(req.url).pathname)).toEqual([
    "/ws",
    "/prompt",
    "/history/comfy",
    "/view",
  ]);
  expect(requests[1]?.body).toMatchObject({
    prompt: {
      "1": { class_type: "CheckpointLoaderSimple", inputs: { ckpt_name: "default" } },
      "7": { class_type: "SaveImage", inputs: { filename_prefix: "flecten" } },
    },
  });
  expect(new URL(requests[3]?.url ?? server.url).searchParams.get("filename")).toBe("image.png");
});

test("AUTOMATIC1111 returns pictures and reports a preview during generation", async () => {
  const previewReported = Promise.withResolvers<void>();
  const steps: ImageStep[] = [];
  route = async (path) => {
    if (path === "/sdapi/v1/txt2img") {
      await previewReported.promise;
      return Response.json({ images: [PNG, PNG] });
    }
    if (path === "/sdapi/v1/progress") return Response.json({ progress: 0.5, current_image: PNG });
    return missing();
  };
  const result = await automatic1111(
    request,
    service("automatic1111"),
    context((step) => {
      steps.push(step);
      if (step.preview) previewReported.resolve();
    }),
  );
  expect(result).toEqual({ images: [picture], notes: [] });
  expect(steps).toContainEqual({ index: 0, stage: "drawing", progress: 0.5, preview: bytes });
  expect(requests[0]?.headers.get("authorization")).toBe(
    `Basic ${Buffer.from("test-key").toString("base64")}`,
  );
  expect(new URL(requests[1]?.url ?? server.url).searchParams.get("skip_current_image")).toBe(
    "false",
  );
});

test("listImageModels lists Gemini generation models and ComfyUI checkpoints", async () => {
  route = (path) => {
    if (path === "/models")
      return Response.json({
        models: [
          {
            name: "models/generate",
            displayName: "Generate",
            supportedGenerationMethods: ["generateContent"],
          },
          { name: "models/embed", supportedGenerationMethods: ["embedContent"] },
        ],
      });
    if (path === "/object_info/CheckpointLoaderSimple")
      return Response.json({
        CheckpointLoaderSimple: {
          input: { required: { ckpt_name: [["image.ckpt"], { tooltip: "Model" }] } },
        },
      });
    return missing();
  };
  expect(await listImageModels(service("gemini"), context())).toEqual({
    checked: true,
    models: [{ id: "generate", name: "Generate" }],
  });
  expect(requests[0]?.headers.get("x-goog-api-key")).toBe("test-key");
  expect(new URL(requests[0]?.url ?? server.url).searchParams.get("pageSize")).toBe("1000");
  expect(await listImageModels(service("comfyui"), context())).toEqual({
    checked: true,
    models: [{ id: "image.ckpt", name: "image.ckpt" }],
  });
});

test("the time limit counts only time without progress", async () => {
  let polls = 0;
  let stuck = false;
  route = (path) => {
    if (path === "/flux") return Response.json({ id: "j", polling_url: url("/status") });
    polls += 1;
    if (stuck) return Response.json({ status: "Generating", progress: 10 });
    return polls < 3
      ? Response.json({ status: "Generating", progress: polls * 30 })
      : Response.json({ status: "Ready", result: { sample: url("/picture.png") } });
  };
  const run = () =>
    generateImages(
      { ...request, model: "flux" },
      { ...service("black-forest-labs", "Slow"), timeoutMs: 2_000 },
      { signal: AbortSignal.timeout(20_000), networkProblem: () => undefined, report: () => {} },
    );
  // Longer than the limit in total, but the progress moves at every poll.
  const started = performance.now();
  expect((await run()).images).toHaveLength(1);
  expect(performance.now() - started).toBeGreaterThan(2_000);
  stuck = true;
  await expect(run()).rejects.toThrow("Slow made no progress for 2 seconds");
}, 15_000);

import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ImagesConfigSchema } from "../../shared/image-generation";
import { imageModels } from "../../src/app/image-ops";
import { mergeSecrets, SECRET_MASK, sanitize } from "../../src/app/provider-secrets";
import { defaultConfig } from "../../src/config/defaults";
import { loadConfig, saveConfig } from "../../src/config/load";
import { setSecretBackend } from "../../src/config/secrets";
import { extractToolMutationPaths } from "../../src/core/loop/path-locks";
import { permissionRequest } from "../../src/core/loop/permission-request";
import type { ImagePart } from "../../src/core/types";
import { resolveImageService } from "../../src/images/service";
import { generateImageTool } from "../../src/tools/image/run";
import type { ToolContext } from "../../src/tools/types";

const PIXEL =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

let server: ReturnType<typeof Bun.serve>;
let cwd = "";
let refuse = false;
let requests: Array<{ path: string; auth: string | null }> = [];

beforeAll(() => {
  server = Bun.serve({
    port: 0,
    fetch(request) {
      const { pathname } = new URL(request.url);
      requests.push({ path: pathname, auth: request.headers.get("authorization") });
      if (pathname.endsWith("/models")) return Response.json({ data: [{ id: "painter" }] });
      if (refuse)
        return Response.json(
          { error: { code: "moderation_blocked", message: "not allowed" } },
          { status: 400 },
        );
      return Response.json({ data: [{ b64_json: PIXEL, revised_prompt: "a calm fox" }] });
    },
  });
  setSecretBackend("file");
});
beforeEach(() => {
  cwd = mkdtempSync(join(tmpdir(), "flecten-image-"));
  requests = [];
  refuse = false;
});
afterEach(() => rmSync(cwd, { recursive: true, force: true }));
afterAll(() => {
  setSecretBackend(undefined);
  server.stop(true);
});

function config() {
  return {
    ...defaultConfig(),
    images: ImagesConfigSchema.parse({
      services: {
        studio: {
          name: "Studio",
          protocol: "openai-images",
          baseUrl: `http://127.0.0.1:${server.port}/v1`,
          apiKey: "studio-secret",
        },
      },
      models: [
        {
          id: "painter",
          service: "studio",
          model: "painter",
          useWhen: "Photos and\nillustrations",
        },
        { id: "poster", service: "studio", model: "poster", useWhen: "Text inside the picture" },
      ],
    }),
  };
}

function context(extra: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s",
    cwd,
    signal: new AbortController().signal,
    logDir: cwd,
    limits: { maxOutputBytes: 1, maxOutputLines: 1, bashTimeoutMs: 1, readLimitLines: 1 },
    reads: {} as never,
    secrets: ["studio-secret"],
    ...extra,
  };
}

function tool() {
  const found = generateImageTool(config());
  if (!found) throw new Error("the tool is missing");
  return found;
}

describe("generate_image", () => {
  test("exists only with models and tells the agent when to use each", () => {
    expect(generateImageTool(defaultConfig())).toBeUndefined();
    const { description, parameters } = tool();
    expect(description).toContain("- `painter` (default): Photos and illustrations");
    expect(description).toContain("- `poster`: Text inside the picture");
    expect(JSON.stringify(parameters)).toContain('"enum":["painter","poster"]');
  });

  test("saves next to existing files, keeps a copy with the chat", async () => {
    const kept: ImagePart[] = [];
    const run = () =>
      tool().execute(
        { prompt: "Лиса в снегу", path: "art/fox.jpg" },
        context({
          saveMedia: async (parts) => {
            kept.push(...parts);
            return [{ id: "a".repeat(64), mediaType: "image/png", bytes: 70 }];
          },
        }),
      );
    const first = await run();
    const second = await run();
    expect(first.ok).toBe(true);
    expect(first.output).toContain("- art/fox.png (1x1)");
    expect(first.attachments).toHaveLength(1);
    expect(first.data).toMatchObject({
      kind: "generated_images",
      model: "painter",
      revisedPrompt: "a calm fox",
      images: [{ path: "art/fox.png", attachmentId: "a".repeat(64), width: 1, height: 1 }],
    });
    expect(second.output).toContain("- art/fox-2.png");
    expect(kept).toHaveLength(2);
    const named = await tool().execute({ prompt: "Лиса в снегу" }, context());
    expect(named.output).toContain("generated-images/лиса-в-снегу.png");
  });

  test("a refused prompt is explained and not retried", async () => {
    refuse = true;
    const result = await tool().execute({ prompt: "x" }, context());
    expect(result.ok).toBe(false);
    expect(result.error).toContain("Do not send the same prompt again");
    expect(result.data).toMatchObject({ kind: "image_error", reason: "moderation" });
    expect(requests).toHaveLength(1);
  });

  test("a missing input picture or a path outside the project fails before the paid request", async () => {
    const missing = await tool().execute({ prompt: "x", images: ["none.png"] }, context());
    const outside = await tool().execute({ prompt: "x", path: "../out.png" }, context());
    writeFileSync(join(cwd, "text.png"), "not a picture");
    const wrong = await tool().execute({ prompt: "x", images: ["text.png"] }, context());
    expect([missing.ok, outside.ok, wrong.ok]).toEqual([false, false, false]);
    expect(requests).toHaveLength(0);
    expect(existsSync(join(cwd, "../out.png"))).toBe(false);
  });

  test("a mask without a picture is refused before the paid request", async () => {
    writeFileSync(join(cwd, "m.png"), "not read");
    const result = await tool().execute({ prompt: "x", mask: "m.png" }, context());
    expect(result.error).toContain("pass that picture in images");
    expect(requests).toHaveLength(0);
  });

  test("asks for write permission on the result and every input, without blocking other calls", async () => {
    const args = { prompt: "x", images: ["a.png"], mask: "m.png" };
    const request = await permissionRequest(
      { id: "1", name: "generate_image", args },
      tool(),
      context(),
    );
    expect(request?.action).toBe("write");
    expect(request?.paths).toContain(join(cwd, "generated-images"));
    expect(request?.paths).toContain(join(cwd, "a.png"));
    expect(request?.paths).toContain(join(cwd, "m.png"));
    expect(extractToolMutationPaths("generate_image", args)).toEqual([]);
  });
});

describe("image service keys", () => {
  test("a key is stored apart, bound to its address and masked for the interface", async () => {
    const path = await saveConfig(cwd, config());
    expect(await Bun.file(path).text()).not.toContain("studio-secret");
    const loaded = await loadConfig(cwd);
    expect(loaded.images?.services.studio?.apiKey).toBe("studio-secret");
    const shown = sanitize(loaded);
    expect(JSON.stringify(shown.images)).not.toContain("studio-secret");
    expect(mergeSecrets(shown, loaded, []).images?.services.studio?.apiKey).toBe("studio-secret");
    expect(
      mergeSecrets(shown, loaded, ["images:studio"]).images?.services.studio?.apiKey,
    ).toBeUndefined();
    const moved = structuredClone(shown);
    if (moved.images?.services.studio) moved.images.services.studio.baseUrl = "https://other.test";
    expect(mergeSecrets(moved, loaded, []).images?.services.studio?.apiKey).toBeUndefined();
    if (moved.images?.services.studio) moved.images.services.studio.apiKey = SECRET_MASK;
    expect(() => mergeSecrets(moved, loaded, [])).toThrow("enter the API key again");
  });

  test("a borrowed provider key goes only to that provider's host", () => {
    const base = defaultConfig();
    const provider = {
      ...Object.values(base.providers)[0],
      baseUrl: "https://gateway.test/v1",
      apiKey: "borrowed",
      apiKeyEnv: undefined,
    };
    const service = resolveImageService(
      {
        providers: { gateway: provider as never },
        images: ImagesConfigSchema.parse({ services: { openai: { provider: "gateway" } } }),
      },
      "openai",
    );
    expect(service.baseUrl).toBe("https://gateway.test/v1");
    expect(service.apiKey).toBe("borrowed");
  });

  test("the settings check lists models and hides the key in errors", async () => {
    const listed = await imageModels({ service: "studio" }, config(), cwd);
    expect(listed).toMatchObject({ ok: true, checked: true, models: [{ id: "painter" }] });
    expect(requests[0]?.auth).toBe("Bearer studio-secret");
    const unknown = await imageModels({ service: "azure" }, config(), cwd);
    expect(unknown.ok).toBe(false);
  });
});

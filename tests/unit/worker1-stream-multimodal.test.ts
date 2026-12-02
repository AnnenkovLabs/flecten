import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { previewFile } from "../../src/app/file-preview";
import { sessionModelOptions } from "../../src/app/session-model-options";
import { defaultConfig } from "../../src/config/defaults";
import { ProviderConfigSchema } from "../../src/config/schema";
import { loadAttachments, pdfHeaderOffset } from "../../src/core/attachments";
import { classifyFailure, RetryPolicy } from "../../src/core/goal/retry";
import { assertHistoryMedia } from "../../src/core/session/media";
import type { ImagePart } from "../../src/core/types/message";
import { createFailoverProvider, ProviderFailure } from "../../src/providers/failover";
import { createGemini } from "../../src/providers/gemini";
import { maxImageRawBytes, scaleRequestImages } from "../../src/providers/image-scale";
import { visionSizingProfile } from "../../src/providers/image-sizing";
import { anthropicMedia } from "../../src/providers/input-media";
import { rateLimitDelayMs, resetRateLimits } from "../../src/providers/rate-limit";
import { createProvider } from "../../src/providers/registry";
import { classifyStreamError, parseSse, StreamError } from "../../src/providers/sse";
import { createProviderFetch } from "../../src/providers/transport";
import type { ModelRequest } from "../../src/providers/types";
import { isPdfSample } from "../../src/tools/read/formats";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

const tempDirs: string[] = [];

afterEach(async () => {
  stopServers();
  resetRateLimits();
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("A4 & A5: SSE semantic stall timeout, idleTimeoutMs wiring & retry classification", () => {
  test("parseSse times out when server sends only keepalive comments or ping events", async () => {
    const encoder = new TextEncoder();
    let timer: ReturnType<typeof setInterval> | undefined;
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        timer = setInterval(() => {
          try {
            controller.enqueue(
              encoder.encode(': keepalive\n\nevent: ping\ndata: {"type":"ping"}\n\n'),
            );
          } catch {}
        }, 15);
      },
      cancel() {
        if (timer) clearInterval(timer);
      },
    });
    let caught: unknown;
    try {
      for await (const _msg of parseSse(body, undefined, 70)) {
        // should stall before any real content arrives
      }
    } catch (error) {
      caught = error;
    } finally {
      if (timer) clearInterval(timer);
    }
    expect(caught).toBeInstanceOf(StreamError);
    expect((caught as StreamError).kind).toBe("timeout");
    expect((caught as StreamError).retryable).toBe(true);
  });

  test("registry wires merged transport.idleTimeoutMs into parseSse", async () => {
    const encoder = new TextEncoder();
    let timer: ReturnType<typeof setInterval> | undefined;
    const server = Bun.serve({
      port: 0,
      fetch() {
        const stream = new ReadableStream<Uint8Array>({
          start(controller) {
            timer = setInterval(() => {
              try {
                controller.enqueue(encoder.encode(": keepalive\n\n"));
              } catch {}
            }, 15);
          },
          cancel() {
            if (timer) clearInterval(timer);
          },
        });
        return new Response(stream, { headers: { "content-type": "text/event-stream" } });
      },
    });
    servers.push(server);
    const config = defaultConfig();
    config.provider = "local";
    config.model = "m";
    config.transport = { timeoutMs: 5_000, idleTimeoutMs: 70, retries: 0 };
    config.providers.local = ProviderConfigSchema.parse({
      protocol: "anthropic-messages",
      baseUrl: `http://127.0.0.1:${server.port}`,
      apiKey: "k",
      models: { m: {} },
    });
    const { provider } = createProvider(config);
    let caught: unknown;
    try {
      await collect(provider.stream({ ...request(), model: "m" }, new AbortController().signal));
    } catch (error) {
      caught = error;
    } finally {
      if (timer) clearInterval(timer);
    }
    expect(caught).toBeInstanceOf(StreamError);
    expect((caught as StreamError).kind).toBe("timeout");
  });

  test("idleResponse cancel swallows underlying reader cancel rejection", async () => {
    const server = Bun.serve({
      port: 0,
      fetch() {
        return new Response("hello", { headers: { "content-type": "text/plain" } });
      },
    });
    servers.push(server);
    const providerFetch = createProviderFetch({ idleTimeoutMs: 1_000 });
    const res = await providerFetch(`http://127.0.0.1:${server.port}`);
    await expect(res.body?.cancel("abort")).resolves.toBeUndefined();
  });

  test("classifyFailure maps ProviderFailure timeout & quota properly", () => {
    const policy = new RetryPolicy({ jitter: 0, baseDelayMs: 100 });
    const timeoutFailure = classifyFailure(new ProviderFailure("timeout", "stalled"));
    expect(timeoutFailure.kind).toBe("network");
    expect(policy.decide(timeoutFailure, 0).retry).toBe(true);

    const quotaWithReset = classifyFailure(
      new ProviderFailure("quota", "quota hit", { retryAfterMs: 2_000 }),
    );
    expect(quotaWithReset.kind).toBe("model_quota");
    expect(policy.decide(quotaWithReset, 0)).toMatchObject({ retry: true, delayMs: 2_000 });

    const billing = classifyFailure({ providerCode: "billing_error" });
    expect(billing.kind).toBe("billing");
    expect(policy.decide(billing, 0).retry).toBe(false);
  });
});

describe("A6: In-stream SSE error classification & cooldown activation", () => {
  test("handles numeric code, string status, billing_error, and usage_limit_reached", () => {
    expect(
      classifyStreamError({
        error: { code: 429, status: "RESOURCE_EXHAUSTED", message: "slow down" },
      }),
    ).toMatchObject({ kind: "rate_limit", status: 429, providerCode: "resource_exhausted" });

    expect(
      classifyStreamError({ error: { code: 403, status: "PERMISSION_DENIED", message: "denied" } }),
    ).toMatchObject({ kind: "unknown", status: 403, providerCode: "permission_denied" });

    expect(classifyStreamError({ error: { code: 402, message: "No credits" } })).toMatchObject({
      kind: "unknown",
      status: 402,
      providerCode: "payment_required",
    });

    expect(
      classifyStreamError({ error: { type: "billing_error", message: "Card declined" } }),
    ).toMatchObject({ kind: "unknown", providerCode: "billing_error" });

    expect(
      classifyStreamError({ error: { code: "usage_limit_reached", message: "Try later" } }),
    ).toMatchObject({ kind: "rate_limit", providerCode: "usage_limit_reached" });
  });

  test("activates recordRateLimit cooldown on HTTP 200 SSE rate-limit error", async () => {
    const server = Bun.serve({
      port: 0,
      fetch() {
        return new Response(
          `data: ${JSON.stringify({
            error: {
              code: 429,
              status: "RESOURCE_EXHAUSTED",
              message: "Rate limited",
              details: [{ retryDelay: "12s" }],
            },
          })}\n\n`,
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    servers.push(server);
    const provider = createGemini(
      runtime(`http://127.0.0.1:${server.port}/v1beta`, { protocol: "gemini" }, "google-sse-rl"),
    );
    let caught: unknown;
    try {
      await collect(provider.stream(request(), new AbortController().signal));
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(StreamError);
    expect((caught as StreamError).kind).toBe("rate_limit");
    expect((caught as StreamError).retryAfterMs).toBeGreaterThan(5_000);
    expect(rateLimitDelayMs("google-sse-rl")).toBeGreaterThan(5_000);
  });
});

describe("A8: Image limits for Anthropic & OpenRouter Claude", () => {
  test("uses Anthropic profile & 3.75 MiB cap for OpenRouter Claude and rejects/omits AVIF or oversized", () => {
    expect(visionSizingProfile("openai-chat", "anthropic/claude-sonnet-4")).toBe("anthropic");
    expect(maxImageRawBytes("openai-chat", "anthropic/claude-sonnet-4")).toBe(3_750_000);

    const avif: ImagePart = {
      mediaType: "image/avif",
      data: Buffer.from("fake-avif").toString("base64"),
      name: "pic.avif",
    };
    expect(() => anthropicMedia(avif)).toThrow("AVIF");
    expect(() =>
      scaleRequestImages(
        {
          ...request(),
          model: "anthropic/claude-sonnet-4",
          messages: [{ role: "user", content: "see", images: [avif] }],
        },
        "openai-chat",
      ),
    ).toThrow("AVIF");

    const historical = scaleRequestImages(
      {
        ...request(),
        model: "claude-sonnet-4-6",
        messages: [
          { role: "user", content: "old", images: [avif] },
          { role: "assistant", content: "ok", reasoning: "", toolCalls: [] },
          { role: "user", content: "follow up" },
        ],
      },
      "anthropic-messages",
    );
    expect(
      historical.messages[0]?.role === "user" && historical.messages[0].images,
    ).toBeUndefined();
    expect(historical.messages[0]?.content).toContain("omitted: Anthropic does not accept AVIF");
  });
});

describe("A9: PDF magic-byte scan up to 1024 bytes", () => {
  test("detects offset %PDF- in isPdfSample, previewFile, and strips preamble in loadAttachments", async () => {
    const dir = await mkdtemp(join(tmpdir(), "flecten-pdf-a9-"));
    tempDirs.push(dir);
    const preamble = Buffer.alloc(128, 0x20);
    const payload = Buffer.from("%PDF-1.7\n1 0 obj\n<<>>\nendobj\n");
    const withPreamble = Buffer.concat([preamble, payload]);
    expect(pdfHeaderOffset(withPreamble)).toBe(128);
    expect(isPdfSample(withPreamble)).toBe(true);

    await writeFile(join(dir, "offset.pdf"), withPreamble);
    await writeFile(join(dir, "invalid.pdf"), "not a pdf at all");

    const preview = await previewFile(dir, "offset.pdf");
    expect(preview.kind).toBe("pdf");
    expect(preview.binary).toBe(true);

    const loaded = await loadAttachments(["offset.pdf", "invalid.pdf"], {
      cwd: dir,
      modalities: ["text", "pdf"],
    });
    expect(loaded.parts).toHaveLength(1);
    expect(
      Buffer.from(loaded.parts[0]?.data ?? "", "base64")
        .toString("utf8")
        .startsWith("%PDF-1.7"),
    ).toBe(true);
    expect(loaded.blocks[0]).toContain("not a valid PDF");
  });
});

describe("A11: Vision-to-text switch & failover image handling", () => {
  test("omits vision option when no usable vision target exists so assertHistoryMedia fails early", () => {
    const config = defaultConfig();
    config.provider = "p";
    config.model = "text-only";
    config.providers = {
      p: ProviderConfigSchema.parse({
        protocol: "openai-chat",
        baseUrl: "http://127.0.0.1:1/v1",
        models: { "text-only": { vision: false, modalities: { input: ["text"] } } },
      }),
    };
    const opts = sessionModelOptions(config);
    expect(opts.vision).toBeUndefined();
    expect(() =>
      assertHistoryMedia(
        [
          {
            role: "user",
            content: "img",
            images: [{ mediaType: "image/png", data: "AA==", name: "a.png" }],
          },
        ],
        opts as Parameters<typeof assertHistoryMedia>[1],
      ),
    ).toThrow("does not accept the saved image attachment");
  });

  test("createFailoverProvider strips images when failing over to a text-only fallback", async () => {
    const seen: ModelRequest[] = [];
    const failover = createFailoverProvider({
      primary: { provider: "p1", model: "vision-m" },
      plan: () => [
        { provider: "p1", model: "vision-m" },
        { provider: "p2", model: "text-m" },
      ],
      supportsImages: (target) => target.model === "vision-m",
      resolve: (target) => ({
        id: target.provider,
        model: target.model,
        async *stream(req) {
          seen.push(req);
          if (target.model === "vision-m") {
            throw new ProviderFailure("server", "503 unavailable", { retryable: false });
          }
          yield { type: "text", delta: "fallback ok" };
          yield { type: "done", reason: "end" };
        },
      }),
    });
    const events = await collect(
      failover.stream(
        {
          ...request(),
          model: "vision-m",
          messages: [
            {
              role: "user",
              content: "describe this",
              images: [{ mediaType: "image/png", data: "AA==", name: "shot.png" }],
            },
          ],
        },
        new AbortController().signal,
      ),
    );
    expect(events.some((e) => e.type === "text" && e.delta === "fallback ok")).toBe(true);
    expect(seen).toHaveLength(2);
    expect(seen[1]?.messages[0]?.role === "user" && seen[1].messages[0].images).toBeUndefined();
    expect(seen[1]?.messages[0]?.content).toContain(
      'fallback model "text-m" does not support image input',
    );
  });
});

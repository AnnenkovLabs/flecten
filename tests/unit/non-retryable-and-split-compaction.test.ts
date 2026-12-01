import { describe, expect, test } from "bun:test";
import { createCompactionState, PROFILE_4 } from "../../src/context";
import { classifyFailure, RetryPolicy } from "../../src/core/goal/retry";
import { compactContextIfNeeded } from "../../src/core/loop/context";
import { halfCutIndex } from "../../src/core/loop/context-cut";
import { splitSummaryChunks } from "../../src/core/pages/transcript";
import { PageWriter } from "../../src/core/pages/writer";
import { failureEvent } from "../../src/core/session/failure";
import type { Message } from "../../src/core/types";
import { LimitError, MissingKeyError } from "../../src/errors";
import { ProviderFailure } from "../../src/providers/failover";
import { ProviderResponseError } from "../../src/providers/response";
import {
  classifyStreamError,
  NON_RETRYABLE_ERROR_CODES,
  StreamError,
} from "../../src/providers/sse";
import { TransportError } from "../../src/providers/transport";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { ToolRegistry } from "../../src/tools/registry";
import { classifyErrorCard } from "../../ui/src/lib/run-errors";

describe("non-retryable error classification and propagation", () => {
  test("classifyStreamError preserves providerCode and status for every NON_RETRYABLE_ERROR_CODES entry", () => {
    for (const code of NON_RETRYABLE_ERROR_CODES) {
      const classified = classifyStreamError({ error: { code, message: `boom ${code}` } });
      expect(classified.kind).toBe("unknown");
      expect(classified.providerCode).toBe(code);
      expect(classified.message).toContain(code);
    }
  });

  test("StreamError and ProviderFailure preserve context_length_exceeded and billing codes", () => {
    const ctxStream = new StreamError("too long", "unknown", {
      providerCode: "context_length_exceeded",
      status: 400,
    });
    expect(ctxStream.code).toBe("context_overflow");
    const ctxFailure = ProviderFailure.from(ctxStream);
    expect(ctxFailure.kind).toBe("context");
    expect(ctxFailure.providerCode).toBe("context_length_exceeded");
    expect(ctxFailure.status).toBe(400);

    const billingStream = new StreamError("no credits", "unknown", {
      providerCode: "insufficient_credits",
      status: 402,
    });
    const billingFailure = ProviderFailure.from(billingStream);
    expect(billingFailure.kind).toBe("quota");
    expect(billingFailure.providerCode).toBe("insufficient_credits");
  });

  test("ProviderResponseError forwards providerCode from StreamError cause", () => {
    const wrapped = new ProviderResponseError(
      {
        protocol: "openai_chat",
        status: "failed",
        outcome: "provider_error",
        frames: 1,
        invalidFrames: 0,
        unsupportedFrames: 0,
        textBytes: 0,
        reasoningBytes: 0,
        toolCalls: 0,
        usage: "missing",
        terminal: false,
        durationMs: 10,
      },
      new StreamError("content blocked", "unknown", {
        providerCode: "content_policy_violation",
        status: 400,
      }),
    );
    expect(wrapped.providerCode).toBe("content_policy_violation");
    const failure = ProviderFailure.from(wrapped);
    expect(failure.kind).toBe("invalid");
    expect(failure.providerCode).toBe("content_policy_violation");
  });

  test("failureEvent preserves providerCode and status across TransportError, StreamError, and wrapped LimitError", () => {
    const transport = new TransportError("out of funds", {
      reason: "http",
      status: 402,
      providerCode: "payment_required",
    });
    const limit = new LimitError("out of funds", "billing", undefined, { cause: transport });
    const event = failureEvent("s1", limit, "out of funds");
    expect(event.type).toBe("error");
    if (event.type === "error") {
      expect(event.limit).toBe("billing");
      expect(event.providerCode).toBe("payment_required");
      expect(event.status).toBe(402);
    }

    const authEvent = failureEvent(
      "s1",
      new MissingKeyError("openai", "OPENAI_API_KEY"),
      "missing",
    );
    if (authEvent.type === "error") {
      expect(authEvent.reason).toBe("missing_api_key");
    }
  });

  test("RetryPolicy performs two-stage split compaction (half then deep) on context_length_exceeded", () => {
    const policy = new RetryPolicy();
    const err = new StreamError("too long", "unknown", { providerCode: "context_length_exceeded" });
    const failure = classifyFailure(err);
    expect(failure.kind).toBe("context");

    const first = policy.decide(failure);
    expect(first.retry).toBe(true);
    expect(first.compact).toBe("half");

    const second = policy.decide(failure);
    expect(second.retry).toBe(true);
    expect(second.compact).toBe("deep");

    const third = policy.decide(failure);
    expect(third.retry).toBe(false);
    expect(third.compact).toBeUndefined();
  });
});

describe("split half-history and chunked iterative compaction", () => {
  test("halfCutIndex splits roughly in half and keeps tool results paired with assistant calls", () => {
    const messages = [
      { role: "user" as const, content: "u1 ".repeat(120) },
      {
        role: "assistant" as const,
        content: "a1 ".repeat(120),
        toolCalls: [{ id: "c1", name: "read", args: {} }],
      },
      { role: "tool" as const, toolCallId: "c1", name: "read", content: "t1 ".repeat(120) },
      { role: "user" as const, content: "u2 ".repeat(120) },
      { role: "assistant" as const, content: "a2 ".repeat(120), toolCalls: [] },
    ];
    const cut = halfCutIndex(messages);
    expect(cut).toBeGreaterThanOrEqual(1);
    expect(cut).toBeLessThan(messages.length);
    expect(messages[cut]?.role).not.toBe("tool");
  });

  test("compactContextIfNeeded with context_overflow_half keeps the newer half verbatim", async () => {
    const messages: Message[] = [
      { role: "user", content: "first task ".repeat(80) },
      { role: "assistant", content: "first reply ".repeat(80), reasoning: "", toolCalls: [] },
      { role: "user", content: "second task ".repeat(80) },
      { role: "assistant", content: "second reply ".repeat(80), reasoning: "", toolCalls: [] },
      { role: "user", content: "latest task ".repeat(80) },
    ];
    const result = await compactContextIfNeeded(messages, {
      system: "system",
      tools: new ToolRegistry([], {
        limits: {
          maxOutputLines: 200,
          maxOutputBytes: 32_768,
          bashTimeoutMs: 10_000,
          readLimitLines: 2_000,
        },
      }),
      contextWindow: 16_000,
      reserveTokens: 1_000,
      compactionState: createCompactionState(),
      takeCompactionRequest: () => ({ reason: "context_overflow_half" }),
      signal: new AbortController().signal,
      emit: () => {},
      toolContext: { logDir: "/tmp/flecten-test-logs" },
    });
    expect(result.compacted).toBe(true);
    // Summary replaces the older half while multiple recent messages stay verbatim.
    expect(messages.length).toBeGreaterThanOrEqual(3);
    expect(messages.at(-1)?.content).toContain("latest task");
  });

  test("PageWriter summarizes oversized spans in chronological chunks iteratively", async () => {
    const requests: ModelRequest[] = [];
    const provider: ModelProvider = {
      id: "mock",
      model: "mock-model",
      async *stream(request: ModelRequest): AsyncGenerator<ModelEvent> {
        requests.push(request);
        const index = requests.length;
        yield {
          type: "text",
          delta: JSON.stringify({
            progress: `chunk ${index} done`,
            locations: `src/file-${index}.ts`,
            instructions: "keep tests green",
            nextSteps: `continue after chunk ${index}`,
            risks: "none",
          }),
        };
        yield { type: "usage", input: 100, output: 40, cached: 0 };
        yield { type: "done", reason: "end" };
      },
    };

    const messages = Array.from({ length: 8 }, (_, idx) => ({
      role: (idx % 2 === 0 ? "user" : "assistant") as "user" | "assistant",
      content: `segment-${idx} ${"x".repeat(1600)}`,
    }));

    const chunks = splitSummaryChunks(messages, 5600);
    expect(chunks.length).toBeGreaterThanOrEqual(2);

    const writer = new PageWriter({
      provider,
      maxOutputTokens: 512,
      contextWindow: 4512, // inputTokens = 2000 -> maxChars = 5600
    });
    const rendered = await writer.write(messages, {
      profile: PROFILE_4,
      targetTokens: 2000,
    });

    expect(requests.length).toBeGreaterThanOrEqual(2);
    expect(requests[1]?.messages[0]?.content).toContain("Prior partial summary");
    expect(requests[1]?.messages[0]?.content).toContain("Next conversation segment to merge");
    expect(rendered).toContain(`chunk ${requests.length} done`);
  });
});

describe("UI classifyErrorCard mapping", () => {
  test("maps every non-retryable error category to its dedicated mascot card", () => {
    expect(
      classifyErrorCard({ kind: "error", id: "1", text: "", providerCode: "insufficient_credits" })
        .kind,
    ).toBe("billing");
    expect(
      classifyErrorCard({ kind: "error", id: "2", text: "", providerCode: "payment_required" })
        .kind,
    ).toBe("billing");
    expect(
      classifyErrorCard({ kind: "error", id: "3", text: "", providerCode: "authentication_error" })
        .kind,
    ).toBe("auth");
    expect(
      classifyErrorCard({ kind: "error", id: "4", text: "", providerCode: "permission_error" })
        .kind,
    ).toBe("permission");
    expect(
      classifyErrorCard({ kind: "error", id: "5", text: "", providerCode: "not_found_error" }).kind,
    ).toBe("not_found");
    expect(
      classifyErrorCard({
        kind: "error",
        id: "6",
        text: "",
        providerCode: "content_policy_violation",
      }).kind,
    ).toBe("content_policy");
    expect(
      classifyErrorCard({ kind: "error", id: "7", text: "", providerCode: "invalid_request_error" })
        .kind,
    ).toBe("invalid_request");
    expect(
      classifyErrorCard({
        kind: "error",
        id: "8",
        text: "",
        providerCode: "context_length_exceeded",
      }).kind,
    ).toBe("context_length");
  });
});

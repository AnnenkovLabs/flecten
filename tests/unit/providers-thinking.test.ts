import { describe, expect, test } from "bun:test";
import type { ModelConfig } from "../../src/config/schema";
import { nearestReasoningEffort } from "../../src/core/types";
import { anthropicThinkingConfig } from "../../src/providers/anthropic-body";
import { geminiThinking, openAiChatThinking } from "../../src/providers/thinking";
import { request } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

describe("provider thinking dialects (OpenCode + oh-my-pi parity)", () => {
  test("never forces thinking on when effort is unset and thinking mode is auto", () => {
    for (const providerId of ["deepseek", "zai", "moonshotai", "alibaba", "openrouter", "nvidia"]) {
      const rt = runtime("https://example.invalid/v1", {}, providerId);
      expect(openAiChatThinking(rt, undefined, "qwen3.8-max", undefined, 16_384)).toEqual({});
    }
  });

  test("Alibaba sends thinking_budget for Qwen3 hybrid models and reasoning_effort for Qwen3.8+", () => {
    const rt = runtime("https://dashscope.aliyuncs.com/compatible-mode/v1", {}, "alibaba");
    expect(openAiChatThinking(rt, undefined, "qwen3-plus", "low", 16_384)).toEqual({
      enable_thinking: true,
      preserve_thinking: true,
      thinking_budget: 2048,
    });
    expect(openAiChatThinking(rt, undefined, "qwen3-plus", "none", 16_384)).toEqual({
      enable_thinking: false,
    });
    expect(openAiChatThinking(rt, undefined, "qwen3.8-max", "low", 65_536)).toEqual({
      enable_thinking: true,
      preserve_thinking: true,
      reasoning_effort: "low",
    });
    expect(openAiChatThinking(rt, undefined, "qwen3-plus", "max", 4096)).toEqual({
      enable_thinking: true,
      preserve_thinking: true,
      thinking_budget: 4095,
    });
  });

  test("DeepSeek V4 sends both thinking.enabled and reasoning_effort, and disables cleanly", () => {
    const rt = runtime("https://api.deepseek.com", {}, "deepseek");
    expect(openAiChatThinking(rt, undefined, "deepseek-v4-pro", "low", 32_768)).toEqual({
      thinking: { type: "enabled" },
      reasoning_effort: "low",
    });
    expect(openAiChatThinking(rt, undefined, "deepseek-v4-pro", "none", 32_768)).toEqual({
      thinking: { type: "disabled" },
    });
  });

  test("Z.AI GLM-5.2 disables cleanly while GLM-5.3+ clamps none to low", () => {
    const rt = runtime("https://api.z.ai/api/paas/v4", {}, "zai");
    expect(openAiChatThinking(rt, undefined, "glm-5.2", "none", 32_768)).toEqual({
      thinking: { type: "disabled" },
    });
    expect(openAiChatThinking(rt, undefined, "glm-5.2", "max", 32_768)).toEqual({
      thinking: { type: "enabled", clear_thinking: false },
      reasoning_effort: "max",
    });
    expect(openAiChatThinking(rt, undefined, "glm-5.3", "none", 32_768)).toEqual({
      thinking: { type: "enabled", clear_thinking: false },
      reasoning_effort: "low",
    });
  });

  test("Moonshot Kimi K3 maps effort and K2.5 toggles thinking", () => {
    const rt = runtime("https://api.moonshot.ai/v1", {}, "moonshotai");
    expect(openAiChatThinking(rt, undefined, "kimi-k3", "medium", 32_768)).toEqual({
      reasoning_effort: "high",
    });
    expect(openAiChatThinking(rt, undefined, "kimi-k3", "none", 32_768)).toEqual({
      reasoning_effort: "low",
    });
    expect(openAiChatThinking(rt, undefined, "kimi-k2.5", "none", 32_768)).toEqual({
      thinking: { type: "disabled" },
    });
    expect(openAiChatThinking(rt, undefined, "kimi-k2.7-code", "none", 32_768)).toEqual({
      thinking: { type: "enabled", keep: "all" },
    });
  });

  test("OpenRouter handles disable, toggle, budget, and effort", () => {
    const rt = runtime("https://openrouter.ai/api/v1", {}, "openrouter");
    expect(openAiChatThinking(rt, undefined, "deepseek/deepseek-v4", "none", 16_384)).toEqual({
      reasoning: { enabled: false },
    });
    expect(
      openAiChatThinking(
        rt,
        { reasoning: true, reasoningMode: "budget" },
        "anthropic/claude-sonnet-4",
        "low",
        16_384,
      ),
    ).toEqual({
      reasoning: { max_tokens: 2048 },
    });
    expect(
      openAiChatThinking(
        rt,
        { reasoning: true, reasoningMode: "toggle" },
        "qwen/qwen3-32b",
        "high",
        16_384,
      ),
    ).toEqual({
      reasoning: { enabled: true },
    });
  });

  test("a detected new-api gateway gets reasoning.effort for Claude that rejects manual thinking", () => {
    const protection = {
      enabled: false,
      inspection: {
        gateway: "new-api" as const,
        confidence: "confirmed" as const,
        evidence: [],
        checkedAt: "2026-12-23T00:00:00.000Z",
      },
    };
    const send = (id: string, overrides = {}, model?: ModelConfig) =>
      openAiChatThinking(
        runtime("https://gateway.invalid/v1", overrides),
        model,
        id,
        "high",
        32_768,
      );
    const nested = { reasoning: { effort: "high" } };
    const flat = { reasoning_effort: "high" };
    for (const id of ["claude-opus-5-6", "claude-fable-5-2", "anthropic/claude-opus-4.7"]) {
      expect(send(id, { protection })).toEqual(nested);
      expect(send(id)).toEqual(flat);
    }
    for (const id of [
      "claude-opus-4-6",
      "claude-haiku-4-5-20251001",
      "claude-sonnet-4-20250514",
      "claude-3-5-sonnet-20241022",
      "gpt-5.6",
    ]) {
      expect(send(id, { protection })).toEqual(flat);
    }
    expect(send("work-model", { protection }, { canonicalId: "claude-sonnet-5-6" })).toEqual(
      nested,
    );
    expect(send("claude-opus-5-6", { protection, thinkingParam: "none" })).toEqual(flat);
    expect(send("claude-opus-5-6", { thinkingParam: "reasoning" })).toEqual(nested);
  });

  test("chat_template_kwargs dialect covers NVIDIA, vLLM, and local engines", () => {
    const rt = runtime("https://integrate.api.nvidia.com/v1", {}, "nvidia");
    expect(openAiChatThinking(rt, undefined, "deepseek-ai/deepseek-v4", "none", 16_384)).toEqual({
      chat_template_kwargs: { thinking: false },
    });
    expect(openAiChatThinking(rt, undefined, "deepseek-ai/deepseek-v4", "low", 16_384)).toEqual({
      chat_template_kwargs: { thinking: true, reasoning_effort: "low" },
    });
    expect(openAiChatThinking(rt, undefined, "qwen/qwen3.8-max", "low", 16_384)).toEqual({
      chat_template_kwargs: { enable_thinking: true, reasoning_effort: "low" },
    });
    expect(openAiChatThinking(rt, undefined, "z-ai/glm-5", "high", 16_384)).toEqual({
      chat_template_kwargs: { enable_thinking: true, clear_thinking: false },
    });
  });

  test("Anthropic clamps minimal to low and handles MiniMax adaptive models", () => {
    const rt = runtime(
      "https://api.anthropic.com",
      { protocol: "anthropic-messages" },
      "anthropic",
    );
    expect(
      anthropicThinkingConfig({ ...request(), model: "claude-opus-4-7", reasoning: "minimal" }, rt),
    ).toEqual({
      thinking: { type: "adaptive", display: "summarized" },
      output_config: { effort: "low" },
    });
    expect(
      anthropicThinkingConfig({ ...request(), model: "MiniMax-M4", reasoning: "none" }, rt),
    ).toEqual({});
    expect(
      anthropicThinkingConfig({ ...request(), model: "MiniMax-M4", reasoning: "low" }, rt),
    ).toEqual({
      thinking: { type: "adaptive" },
      output_config: { effort: "low" },
    });
  });

  test("Gemini maps max to high, handles toggle mode, and honors provider thinking disabled", () => {
    expect(geminiThinking("gemini-3.1-pro", undefined, "max")).toEqual({
      thinkingConfig: { includeThoughts: true, thinkingLevel: "high" },
    });
    expect(geminiThinking("gemini-2.5-flash", { reasoningMode: "toggle" }, "none")).toEqual({
      thinkingConfig: { includeThoughts: false, thinkingBudget: 0 },
    });
    expect(geminiThinking("gemini-3.1-pro", undefined, undefined, "disabled")).toEqual({
      thinkingConfig: { includeThoughts: false, thinkingLevel: "minimal" },
    });
  });

  test("nearestReasoningEffort clamps down on tie rather than silently upgrading", () => {
    expect(nearestReasoningEffort("medium", ["low", "high", "max"])).toBe("low");
    expect(nearestReasoningEffort("xhigh", ["low", "medium", "high"])).toBe("high");
  });
});

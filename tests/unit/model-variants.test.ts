import { describe, expect, test } from "bun:test";
import { effortFamilies, splitEffort } from "../../shared/model-variants";
import { markModelFamilies } from "../../src/app/model-families";
import { ProviderConfigSchema } from "../../src/config/schema";
import { formatModelName } from "../../ui/src/lib/model-name";
import { cacheWarning, type Selection } from "../../ui/src/lib/models/cache-warning";
import {
  levelsOf,
  listModels,
  modelLabel,
  pickLevel,
  switchModel,
} from "../../ui/src/lib/models/choice";
import type { ModelInfo } from "../../ui/src/lib/types";

const nothing = () => false;
const families = (ids: string[], known: string[] = []) =>
  Object.fromEntries(effortFamilies(ids, (id) => known.includes(id)));

describe("level ids", () => {
  test("reads the level last, before thinking or fast, or in brackets", () => {
    expect(splitEffort("claude-opus-5-5-high")).toEqual({
      base: "claude-opus-5-5",
      effort: "high",
    });
    expect(splitEffort("claude-opus-5-5-max-thinking")).toEqual({
      base: "claude-opus-5-5-thinking",
      effort: "max",
    });
    expect(splitEffort("opus 5.5 (xhigh)")).toEqual({ base: "opus 5.5", effort: "xhigh" });
    expect(splitEffort("claude-opus-5-5")).toBeUndefined();
    expect(splitEffort("high")).toBeUndefined();
  });

  test("folds siblings, a listed base and a base the catalog knows", () => {
    expect(families(["o-5-high", "o-5-low"])).toEqual({ "o-5-high": "o-5", "o-5-low": "o-5" });
    expect(families(["o-5", "o-5-medium"])).toEqual({ "o-5-medium": "o-5" });
    expect(families(["sonnet-5-5-medium"], ["sonnet-5-5"])).toEqual({
      "sonnet-5-5-medium": "sonnet-5-5",
    });
  });

  test("leaves names that only end like a level", () => {
    expect(families(["qwen-max"])).toEqual({});
    expect(families(["qwen-max", "qwen-plus"], ["qwen-max"])).toEqual({});
    expect(families(["gpt-6-codex-max"])).toEqual({});
    // Listed beside its base, but the catalog has it as a model of its own.
    expect(families(["gpt-6-codex", "gpt-6-codex-max"], ["gpt-6-codex-max"])).toEqual({});
    expect(effortFamilies(["qwen-max"], nothing).size).toBe(0);
  });

  test("a level takes the base model's limits and price, not its level controls", async () => {
    const provider = ProviderConfigSchema.parse({
      protocol: "openai-chat",
      baseUrl: "http://127.0.0.1:1/v1",
      models: { "o-5-5-high": {}, "o-5-5-low": { context: 1000 }, "qwen-max": {} },
    });
    await markModelFamilies(provider, async (id) =>
      id === "o-5-5"
        ? {
            context: 200_000,
            output: 8000,
            cost: { input: 5, output: 25 },
            reasoningLevels: ["low"],
          }
        : undefined,
    );
    expect(provider.models["o-5-5-high"]).toMatchObject({
      effortOf: "o-5-5",
      context: 200_000,
      cost: { input: 5 },
    });
    expect(provider.models["o-5-5-high"]?.reasoningLevels).toBeUndefined();
    expect(provider.models["o-5-5-low"]).toMatchObject({ context: 1000 });
    expect(provider.models["o-5-5-low"]?.output).toBeUndefined();
    expect(provider.models["qwen-max"]?.effortOf).toBeUndefined();
  });
});

const level = (info: ModelInfo = {}): ModelInfo => ({ effortOf: "claude-opus-5-5", ...info });
const gateway: Record<string, ModelInfo> = {
  "claude-opus-5-5-high": level(),
  "claude-opus-5-5-low": level(),
  "claude-opus-5-5-max": level(),
  plain: { reasoning: true, reasoningLevels: ["low", "medium"] },
  switch: { reasoning: true, reasoningMode: "toggle" },
};

describe("picker choice", () => {
  test("shows one line per family under a readable name", () => {
    expect(listModels(gateway).map((entry) => entry.name)).toEqual([
      "Claude Opus 5.5",
      "Plain",
      "Switch",
    ]);
    expect(modelLabel(gateway, "claude-opus-5-5-high")).toEqual({
      name: "Claude Opus 5.5",
      level: "high",
    });
    expect(formatModelName("anthropic/claude-sonnet-4-5-20250929")).toBe("Claude Sonnet 4.5");
    expect(formatModelName("gpt-4o-2024-08-06")).toBe("GPT 4o");
  });

  test("a level picks the sibling id and sends no level of its own", () => {
    expect(levelsOf(gateway, "claude-opus-5-5-high")).toEqual({
      levels: ["low", "high", "max"],
      auto: false,
      toggle: false,
    });
    expect(pickLevel(gateway, "claude-opus-5-5-high", "max")).toEqual({
      model: "claude-opus-5-5-max",
      reasoning: "auto",
    });
  });

  test("switching keeps the level, else the nearest one", () => {
    expect(switchModel(gateway, "claude-opus-5-5-low", "medium").model).toBe("claude-opus-5-5-low");
    expect(switchModel(gateway, "plain", "max")).toEqual({ model: "plain", reasoning: "medium" });
    expect(switchModel(gateway, "plain", "auto").reasoning).toBe("auto");
    expect(switchModel(gateway, "switch", "high").reasoning).toBe("auto");
  });
});

describe("cache warning", () => {
  const current: Selection = { provider: "a", model: "m", reasoning: "auto", variant: undefined };
  const context = (used: number, replied = true) => ({
    used,
    window: 200_000,
    reserve: 0,
    source: "provider" as const,
    percent: 0,
    level: "ok" as const,
    autoAt: 100,
    usage: {
      total: { input: used, output: replied ? 10 : 0, cached: 0 },
      models: [],
      lastTurnCost: 0,
      runCost: 0,
      completedCost: 0,
      provider: "a",
      model: "m",
    },
  });
  const other = { ...current, model: "other" };
  const deeper = { ...current, reasoning: "high" as const };

  test("asks once the chat is worth re-reading, pricing only what is known", () => {
    expect(
      cacheWarning(current, other, { cost: { input: 5, output: 1 } }, context(124_000)),
    ).toEqual({ tokens: 124_000, cost: 0.62, compact: true });
    expect(cacheWarning(current, other, undefined, context(20_000))).toEqual({
      tokens: 20_000,
      cost: undefined,
      compact: false,
    });
  });

  test("stays quiet for a small or unanswered chat and for a level the cache survives", () => {
    expect(cacheWarning(current, other, undefined, context(9000))).toBeUndefined();
    expect(cacheWarning(current, other, undefined, context(50_000, false))).toBeUndefined();
    expect(cacheWarning(current, current, undefined, context(50_000))).toBeUndefined();
    const keeps = { keepsCacheOnEffortChange: true };
    expect(cacheWarning(current, deeper, keeps, context(50_000))).toBeUndefined();
    expect(cacheWarning(current, other, keeps, context(50_000))).toBeDefined();
    expect(cacheWarning(current, deeper, {}, context(50_000))).toBeDefined();
    // Thinking off and back on loses the cache either way.
    const off = { ...current, reasoning: "none" as const };
    expect(cacheWarning(current, off, keeps, context(50_000))).toBeDefined();
    expect(cacheWarning(off, deeper, keeps, context(50_000))).toBeDefined();
  });
});

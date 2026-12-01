import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { reconcileProviderModels } from "../../src/app/provider-model-reconcile";
import { createTwin } from "../../src/app/twin-factory";
import { defaultConfig } from "../../src/config/defaults";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { ModelProvider } from "../../src/providers/types";

function baseConfig() {
  const config = defaultConfig();
  config.provider = "openai";
  config.model = "main-model";
  const openai = config.providers.openai;
  if (!openai) throw new Error("openai default provider missing");
  config.providers.openai = {
    ...openai,
    apiKey: "test-key",
    models: {
      "main-model": { tools: true, reasoning: true },
      "twin-fast": {
        tools: true,
        reasoning: true,
        variants: { crisp: { reasoning: "low" } },
      },
      "no-tools": { tools: false },
      "disabled-model": { tools: true, disabled: true },
    },
  };
  return config;
}

describe("Twin model configuration", () => {
  test("schema accepts a valid configured twin.model with reasoning and variant", () => {
    const config = baseConfig();
    config.twin = {
      model: { provider: "openai", model: "twin-fast", reasoning: "low", variant: "crisp" },
    };
    const parsed = HarnessConfigSchema.safeParse(config);
    expect(parsed.success).toBe(true);
    if (parsed.success) {
      expect(parsed.data.twin?.model).toEqual({
        provider: "openai",
        model: "twin-fast",
        reasoning: "low",
        variant: "crisp",
      });
    }
  });

  test("schema rejects disabled, toolless, or unknown-variant twin.model choices", () => {
    const disabled = baseConfig();
    disabled.twin = { model: { provider: "openai", model: "disabled-model" } };
    expect(HarnessConfigSchema.safeParse(disabled).success).toBe(false);

    const noTools = baseConfig();
    noTools.twin = { model: { provider: "openai", model: "no-tools" } };
    expect(HarnessConfigSchema.safeParse(noTools).success).toBe(false);

    const badVariant = baseConfig();
    badVariant.twin = { model: { provider: "openai", model: "twin-fast", variant: "missing" } };
    expect(HarnessConfigSchema.safeParse(badVariant).success).toBe(false);
  });

  test("reconcileProviderModels clears removed twin models and stale variants", () => {
    const config = baseConfig();
    config.twin = {
      model: { provider: "openai", model: "twin-fast", variant: "crisp" },
    };
    const openai = config.providers.openai;
    if (!openai?.models["twin-fast"]) throw new Error("twin-fast model missing");
    delete openai.models["twin-fast"].variants;
    expect(reconcileProviderModels(config, "openai")).toEqual([]);
    expect(config.twin.model?.variant).toBeUndefined();
    expect(config.twin.model?.model).toBe("twin-fast");

    delete openai.models["twin-fast"];
    const warnings = reconcileProviderModels(config, "openai");
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain('Twin model "twin-fast"');
    expect(config.twin.model).toBeUndefined();
  });

  test("createTwin resolves config.twin.model as default target when no trainingModel override is set", async () => {
    const dir = await mkdtemp(join(tmpdir(), "flecten-twin-model-"));
    try {
      const config = baseConfig();
      config.twin = { model: { provider: "openai", model: "twin-fast" } };
      const dummyProvider: ModelProvider = {
        id: "openai",
        model: "twin-fast",
        async *stream() {
          yield { type: "done", reason: "end" };
        },
      };
      const twin = await createTwin(dir, {
        config: () => config,
        provider: () => dummyProvider,
      });
      const snapshot = await twin.get();
      expect(snapshot.training.provider).toBe("openai");
      expect(snapshot.training.model).toBe("twin-fast");
      await twin.dispose();
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

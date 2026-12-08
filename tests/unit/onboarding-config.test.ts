import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  isOnboardingRequired,
  mergeCompletedOnboardingSteps,
  ONBOARDING_STEPS,
  pendingOnboardingSteps,
} from "../../shared/onboarding";
import { telemetryEventCategory } from "../../shared/telemetry";
import { loadConfig, saveConfig } from "../../src/config/load";
import { HarnessConfigSchema } from "../../src/config/schema";
import { TelemetryRuntime } from "../../src/observability/telemetry";
import { hasConnectedProvider } from "../../ui/src/lib/onboarding-providers";
import type { AgentInfo, HarnessSettings } from "../../ui/src/lib/types";

const tempDirs: string[] = [];
afterEach(async () => {
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function makeTempDir(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

describe("onboarding config defaults and upgrade behavior", () => {
  test("fresh installs and legacy configs without onboarding require onboarding until completed", async () => {
    const freshDir = await makeTempDir("flecten-onboarding-fresh-");
    const freshConfig = await loadConfig(freshDir);
    expect(freshConfig.onboarding?.completed).toBe(false);
    expect(freshConfig.telemetry).toEqual({ enabled: true });

    const upgradedDir = await makeTempDir("flecten-onboarding-upgrade-");
    const upgradedPath = join(upgradedDir, "flecten.config.json");
    await writeFile(
      upgradedPath,
      JSON.stringify({ useDefaults: true, provider: "openai", model: "gpt-5.1" }, null, 2),
    );
    const upgradedConfig = await loadConfig(upgradedDir, upgradedPath);
    expect(upgradedConfig.onboarding?.completed).toBe(false);

    upgradedConfig.onboarding = { completed: true, completedSteps: [...ONBOARDING_STEPS] };
    upgradedConfig.telemetry = { enabled: true, diagnostics: true, usage: false };
    await saveConfig(upgradedDir, upgradedConfig, { path: upgradedPath });
    const saved = await loadConfig(upgradedDir, upgradedPath);
    expect(saved.onboarding).toEqual({ completed: true, completedSteps: [...ONBOARDING_STEPS] });
    expect(saved.telemetry).toEqual({ enabled: true, diagnostics: true, usage: false });
  });

  test("computes unseen onboarding sections for fresh, legacy, and upgraded profiles", () => {
    // Brand-new install with no provider sees all steps.
    expect(isOnboardingRequired({ completed: false })).toBe(true);
    expect(pendingOnboardingSteps({ completed: false }, { providerConnected: false })).toEqual([
      "provider",
      "theme",
      "telemetry",
    ]);

    // Pre-onboarding upgrade with an already connected provider skips API and shows theme + telemetry.
    expect(pendingOnboardingSteps({ completed: false }, { providerConnected: true })).toEqual([
      "theme",
      "telemetry",
    ]);

    // Upgraded user who finished prior onboarding (completed: true, no completedSteps) only sees theme.
    expect(isOnboardingRequired({ completed: true })).toBe(true);
    expect(pendingOnboardingSteps({ completed: true }, { providerConnected: true })).toEqual([
      "theme",
    ]);
    expect(pendingOnboardingSteps({ completed: true }, { providerConnected: false })).toEqual([
      "theme",
    ]);

    // Merging finished steps produces the full canonical list and satisfies onboarding.
    const merged = mergeCompletedOnboardingSteps({ completed: true }, ["theme"]);
    expect(merged).toEqual(["provider", "theme", "telemetry"]);
    expect(isOnboardingRequired({ completed: true, completedSteps: merged })).toBe(false);
    expect(pendingOnboardingSteps({ completed: true, completedSteps: merged })).toEqual([]);

    // Reopening onboarding manually always shows every step.
    expect(
      pendingOnboardingSteps({ completed: true, completedSteps: merged }, { forceFull: true }),
    ).toEqual(["provider", "theme", "telemetry"]);
  });

  test("detects whether the user already has a connected API or local provider", () => {
    const baseConfig = {
      provider: "openai",
      model: "gpt-5.1",
      providers: {
        openai: {
          protocol: "openai-responses",
          baseUrl: "https://api.openai.com/v1",
          headers: {},
          models: {},
        },
        ollama: {
          protocol: "openai-chat",
          baseUrl: "http://127.0.0.1:11434/v1",
          headers: {},
          models: {},
        },
      },
    } as unknown as HarnessSettings;

    const noKeysInfo = {
      providers: [
        { id: "openai", apiKeySet: false, keySource: "none" },
        { id: "ollama", apiKeySet: false, keySource: "none" },
      ],
    } as unknown as AgentInfo;

    expect(hasConnectedProvider(baseConfig, noKeysInfo)).toBe(false);

    const withKeyInfo = {
      providers: [{ id: "anthropic", apiKeySet: true, keySource: "stored" }],
    } as unknown as AgentInfo;
    expect(hasConnectedProvider(baseConfig, withKeyInfo)).toBe(true);

    const activeLocalWithModels = {
      ...baseConfig,
      provider: "ollama",
      providers: {
        ...baseConfig.providers,
        ollama: {
          ...baseConfig.providers.ollama,
          models: { "qwen2.5-coder": { name: "Qwen 2.5 Coder" } },
        },
      },
    } as unknown as HarnessSettings;
    expect(hasConnectedProvider(activeLocalWithModels, noKeysInfo)).toBe(true);
  });
});

describe("granular telemetry categories", () => {
  test("classifies technical diagnostics and feature usage events cleanly", () => {
    expect(telemetryEventCategory("app.crashed")).toBe("diagnostics");
    expect(telemetryEventCategory("tool.failed")).toBe("diagnostics");
    expect(telemetryEventCategory("provider.retry")).toBe("diagnostics");
    expect(telemetryEventCategory("ui.error")).toBe("diagnostics");
    expect(telemetryEventCategory("ui.screen_viewed")).toBe("usage");
    expect(telemetryEventCategory("ui.action")).toBe("usage");
    expect(telemetryEventCategory("feature.ide")).toBe("usage");
    expect(telemetryEventCategory("run.started")).toBe("usage");
  });

  test("filters events independently for diagnostics and usage switches", async () => {
    const delivered: string[] = [];
    const server = Bun.serve({
      port: 0,
      async fetch(request) {
        const body = (await request.json()) as { batch: Array<{ event: string }> };
        delivered.push(...body.batch.map((item) => item.event));
        return Response.json({ status: 1 });
      },
    });
    const cwd = await makeTempDir("flecten-telemetry-cat-");
    const profile = await makeTempDir("flecten-telemetry-cat-prof-");
    let config = HarnessConfigSchema.parse({
      telemetry: {
        enabled: true,
        diagnostics: true,
        usage: false,
        endpoint: server.url.toString(),
      },
    });
    const runtime = new TelemetryRuntime({
      cwd,
      getConfig: () => config,
      getInfo: () => undefined,
      env: {
        FLECTEN_PROFILE: profile,
        FLECTEN_POSTHOG_API_KEY: "phc_cat_test",
        FLECTEN_TELEMETRY: "1",
      },
      flushIntervalMs: 0,
    });

    try {
      await runtime.init();
      expect(runtime.status()).toMatchObject({
        enabled: true,
        diagnostics: true,
        usage: false,
        active: true,
      });
      runtime.capture("tool.failed", { tool: "bash" });
      runtime.capture("ui.screen_viewed", { screen: "agent" });
      runtime.capture("feature.ide", { action: "file_write" });
      await runtime.sendManual();
      expect(delivered).toEqual(["tool.failed", "telemetry.ping"]);

      delivered.length = 0;
      config = HarnessConfigSchema.parse({
        telemetry: {
          enabled: true,
          diagnostics: false,
          usage: true,
          endpoint: server.url.toString(),
        },
      });
      expect(runtime.status()).toMatchObject({
        enabled: true,
        diagnostics: false,
        usage: true,
        active: true,
      });
      runtime.capture("tool.failed", { tool: "bash" });
      runtime.capture("ui.action", { action: "new_task" });
      await runtime.sendManual();
      expect(delivered).toEqual(["ui.action", "telemetry.ping"]);

      delivered.length = 0;
      config = HarnessConfigSchema.parse({
        telemetry: {
          enabled: true,
          diagnostics: false,
          usage: false,
          endpoint: server.url.toString(),
        },
      });
      expect(runtime.status().active).toBe(false);
      await expect(runtime.sendManual()).rejects.toThrow("Telemetry is disabled in settings");
    } finally {
      server.stop(true);
    }
  });
});

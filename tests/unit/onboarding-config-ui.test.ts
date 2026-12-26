import { describe, expect, test } from "bun:test";
import {
  isOnboardingRequired,
  mergeCompletedOnboardingSteps,
  pendingOnboardingSteps,
} from "../../shared/onboarding";
import { telemetryEventCategory } from "../../shared/telemetry";
import { hasConnectedProvider } from "../../ui/src/lib/onboarding-providers";
import type { AgentInfo, HarnessSettings } from "../../ui/src/lib/types";

describe("onboarding config defaults and upgrade behavior", () => {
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
});

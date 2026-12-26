import { describe, expect, test } from "bun:test";
import { TelemetryTrackCommandSchema } from "../../shared/telemetry";

describe("telemetry zero-PII sanitization", () => {
  test("validates telemetry.track commands strictly", () => {
    expect(
      TelemetryTrackCommandSchema.safeParse({
        type: "telemetry.track",
        event: "ui.screen_viewed",
        properties: {
          screen: "agent",
          surface: "changes",
          layout: "split",
          viewport_bucket: "wide",
        },
      }).success,
    ).toBe(true);

    expect(
      TelemetryTrackCommandSchema.safeParse({
        type: "telemetry.track",
        event: "ui.screen_viewed",
        properties: {
          screen: "agent",
          surface: "changes",
          layout: "split",
          viewport_bucket: "wide",
          prompt: "secret user prompt",
        },
      }).success,
    ).toBe(false);

    expect(
      TelemetryTrackCommandSchema.safeParse({
        type: "telemetry.track",
        event: "shell.error",
        properties: {
          kind: "renderer_load_failed",
          error_code: -6,
        },
      }).success,
    ).toBe(true);

    expect(
      TelemetryTrackCommandSchema.safeParse({
        type: "telemetry.track",
        event: "custom.leak",
        properties: { text: "nope" },
      }).success,
    ).toBe(false);
  });
});

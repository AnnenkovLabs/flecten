import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { type AppHarness, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("a long model name leaves no gap before the reasoning control", async ({
  browserName: _,
}, info) => {
  const directory = mkdtempSync(join(tmpdir(), "flecten-long-model-"));
  const cwd = join(directory, "project");
  mkdirSync(cwd);
  writeFileSync(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      provider: "primary",
      model: "long",
      providers: {
        primary: {
          name: "Primary",
          protocol: "openai-chat",
          baseUrl: "http://127.0.0.1:1/v1",
          models: {
            long: {
              name: "DeepSeek V4.1 Flash 1214 Abliterated Extended",
              context: 200000,
              reasoning: true,
              tools: true,
            },
          },
        },
      },
      catalog: { autoRefresh: false },
    }),
  );
  let harness: AppHarness | undefined;
  try {
    harness = await launchApp({ cwd, userData: join(directory, "profile") });
    const { page } = harness;
    await expect(page.locator("#prompt")).toBeVisible();
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await page.setViewportSize({ width, height });
      const model = await page.locator(".composer-left .model-button").boundingBox();
      const next = await page.locator(".composer-left .composer-select").first().boundingBox();
      if (!model || !next) throw new Error("Composer controls are missing");
      expect(next.x - (model.x + model.width)).toBeLessThan(10);
      expect(next.x).toBeGreaterThanOrEqual(model.x + model.width);
      await hiddenScreenshot(harness, info.outputPath(`${width}.png`));
    }
  } finally {
    await harness?.close();
    rmSync(directory, { recursive: true, force: true });
  }
});

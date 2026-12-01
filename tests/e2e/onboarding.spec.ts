import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { type AppHarness, environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const problem = environmentProblem();

test.describe("onboarding flows", () => {
  test.skip(Boolean(problem), problem ?? "");

  test("shows API and telemetry steps when no provider is connected, and persists choices", async () => {
    const cwd = mkdtempSync(join(tmpdir(), "flecten-e2e-onboard-fresh-"));
    writeFileSync(
      join(cwd, "flecten.config.json"),
      JSON.stringify(
        {
          useDefaults: false,
          provider: "openai",
          model: "test-model",
          providers: {
            openai: {
              name: "OpenAI",
              protocol: "openai-responses",
              baseUrl: "https://api.openai.com/v1",
              models: {
                "test-model": { name: "Test Model", context: 128000, output: 16384, tools: true },
              },
            },
          },
          catalog: { autoRefresh: false },
          sandbox: { enabled: false },
        },
        null,
        2,
      ),
    );
    let app: AppHarness | undefined;
    try {
      app = await launchApp({ cwd, onboardingRequired: true, locale: "ru" });
      const { page } = app;
      const dialog = page.locator("dialog.onboarding");
      await expect(dialog).toBeVisible({ timeout: 15_000 });
      await expect(dialog.getByRole("heading", { name: "Подключите модель" })).toBeVisible();

      // Enter an API key for Anthropic and verify Continue activates.
      await dialog.getByRole("radio", { name: /Anthropic/ }).click();
      const continueBtn = dialog.getByRole("button", { name: "Продолжить" });
      await expect(continueBtn).toBeDisabled();
      const keyInput = dialog.locator('input[type="password"]').first();
      await keyInput.fill("sk-ant-test-onboarding-key");
      await expect(continueBtn).toBeEnabled();

      // Advance to Step 2 (Telemetry).
      await continueBtn.click();
      await expect(
        dialog.getByRole("heading", { name: "Помогите сделать Flecten лучше" }),
      ).toBeVisible();

      const masterSwitch = dialog.getByLabel(/Делиться анонимной телеметрией/);
      const diagnosticsSwitch = dialog.getByLabel(/Ошибки и стабильность/);
      const usageSwitch = dialog.getByLabel(/Использование функций/);
      await expect(masterSwitch).toBeChecked();
      await expect(diagnosticsSwitch).toBeVisible();
      await expect(usageSwitch).toBeVisible();
      await expect(diagnosticsSwitch).toBeChecked();
      await expect(usageSwitch).toBeChecked();

      await usageSwitch.click({ force: true });
      await expect(usageSwitch).not.toBeChecked();
      await expect(diagnosticsSwitch).toBeChecked();
      await expect(masterSwitch).toBeChecked();
      await expect(dialog.getByText("Только стабильность")).toBeVisible();

      // Finish onboarding.
      await dialog.getByRole("button", { name: "Начать работу" }).click();
      await expect(dialog).toBeHidden({ timeout: 15_000 });

      const saved = JSON.parse(readFileSync(join(cwd, "flecten.config.json"), "utf8")) as {
        onboarding?: { completed?: boolean };
        provider?: string;
        telemetry?: { enabled?: boolean; diagnostics?: boolean; usage?: boolean };
      };
      expect(saved.onboarding?.completed).toBe(true);
      expect(saved.provider).toBe("anthropic");
      expect(saved.telemetry).toEqual({ enabled: true, diagnostics: true, usage: false });

      // Reloading must not show onboarding again.
      await page.reload();
      await page.waitForSelector('#prompt[contenteditable="true"]', { timeout: 15_000 });
      await expect(page.locator("dialog.onboarding")).toHaveCount(0);

      // Settings > About reflects saved telemetry and lets user reopen full onboarding.
      await page.getByRole("button", { name: "Настройки" }).first().click();
      const settingsDialog = page.locator("dialog.st-dialog").first();
      await expect(settingsDialog).toBeVisible({ timeout: 10_000 });
      await settingsDialog.getByRole("button", { name: "О программе" }).click();
      await expect(settingsDialog.getByLabel(/Отправлять анонимную телеметрию/)).toBeChecked();
      await expect(settingsDialog.getByLabel(/Техническая телеметрия и ошибки/)).toBeChecked();
      await expect(settingsDialog.getByLabel(/Анонимная статистика функций/)).not.toBeChecked();

      await settingsDialog.getByRole("button", { name: "Показать онбординг снова" }).click();
      await expect(dialog).toBeVisible({ timeout: 10_000 });
      await expect(dialog.getByRole("heading", { name: "Подключите модель" })).toBeVisible();
      await dialog.getByRole("button", { name: "Закрыть" }).click();
      await expect(dialog).toBeHidden({ timeout: 10_000 });

      expect(app.consoleErrors).toEqual([]);
    } finally {
      await app?.close();
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  test("shows only telemetry on upgrade when a provider is already connected", async () => {
    const app: AppHarness = await launchApp({ onboardingRequired: true, locale: "ru" });
    try {
      const { page, cwd } = app;
      // Default E2E fixture already has a connected local provider; remove `onboarding` to simulate upgrading.
      const dialog = page.locator("dialog.onboarding");
      await expect(dialog).toBeVisible({ timeout: 15_000 });
      await expect(
        dialog.getByRole("heading", { name: "Помогите сделать Flecten лучше" }),
      ).toBeVisible();
      await expect(dialog.getByRole("button", { name: "Назад" })).toHaveCount(0);
      await expect(dialog.getByLabel(/Ошибки и стабильность/)).toBeChecked();
      await expect(dialog.getByLabel(/Использование функций/)).toBeChecked();

      const shotDir = process.env.FLECTEN_ONBOARDING_SHOTS;
      if (shotDir) {
        await page.setViewportSize({ width: 1480, height: 940 });
        await hiddenScreenshot(app, join(shotDir, "upgrade-telemetry-1480x940.png"));
      }

      await dialog.getByRole("button", { name: "Начать работу" }).click();
      await expect(dialog).toBeHidden({ timeout: 15_000 });

      const saved = JSON.parse(readFileSync(join(cwd, "flecten.config.json"), "utf8")) as {
        onboarding?: { completed?: boolean };
        provider?: string;
        telemetry?: { enabled?: boolean; diagnostics?: boolean; usage?: boolean };
      };
      expect(saved.onboarding?.completed).toBe(true);
      expect(saved.provider).toBe("e2e");
      expect(saved.telemetry).toEqual({ enabled: true, diagnostics: true, usage: true });
      expect(app.consoleErrors).toEqual([]);
    } finally {
      await app.close();
    }
  });
});

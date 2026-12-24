import { mkdtempSync, rmSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { chooseSelect } from "./custom-select";
import { environmentProblem, launchApp } from "./fixtures";

test.skip(Boolean(environmentProblem()), environmentProblem());

test("local speech offers to pick a model before the engine is installed and persists", async () => {
  const voiceHome = mkdtempSync(join(tmpdir(), "flecten-e2e-voice-"));
  const h = await launchApp({ voiceHome });
  try {
    const { page, app } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    const engine = dialog.getByRole("combobox", { name: "Движок распознавания", exact: true });
    await chooseSelect(engine, "local");
    // Never pressed: it downloads the engine.
    const pick = dialog.getByRole("button", { name: "Подобрать модель", exact: true });
    await expect(pick).toBeVisible();
    await expect(dialog.getByText("занимает около 23 МБ")).toBeVisible();
    await expect(dialog.getByRole("combobox", { name: "Язык речи", exact: true })).toHaveAttribute(
      "value",
      "auto",
    );
    await expect(dialog.getByLabel("Модель распознавания", { exact: true })).toHaveCount(0);
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await app.evaluate(
        ({ BrowserWindow }, size) => {
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height);
        },
        { width, height },
      );
      await page.setViewportSize({ width, height });
      await pick.scrollIntoViewIfNeeded();
      await expect(pick).toBeInViewport();
      expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(
        false,
      );
      await page.screenshot({ path: `.flecten/local-voice-engine-${width}x${height}.png` });
    }
    await dialog.getByRole("button", { name: "Сохранить", exact: true }).click();
    await expect(dialog.getByText("Сохранено", { exact: true })).toBeVisible();
    const saved = JSON.parse(await readFile(join(h.cwd, "flecten.config.json"), "utf8"));
    expect(saved.voice).toMatchObject({ engine: "local" });
    await dialog.getByRole("button", { name: "Закрыть", exact: true }).click();
    await page.reload();
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    await expect(engine).toHaveAttribute("value", "local");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
    rmSync(voiceHome, { recursive: true, force: true });
  }
});

test("an installed model converts the recorded microphone audio into the draft", async () => {
  test.skip(
    !process.env.FLECTEN_VOICE_SMOKE_AUDIO || !process.env.FLECTEN_VOICE_HOME,
    "Requires prepared local models and a public microphone WAV",
  );
  test.setTimeout(240_000);
  const h = await launchApp({
    fakeMicrophone: true,
    fakeMicrophoneFile: process.env.FLECTEN_VOICE_SMOKE_AUDIO ?? "",
    voiceHome: process.env.FLECTEN_VOICE_HOME ?? "",
  });
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await chooseSelect(
      dialog.getByRole("combobox", { name: "Движок распознавания", exact: true }),
      "local",
    );
    const row = dialog.locator('[data-model="parakeet-ultra"]');
    // Installed beforehand, so choosing it downloads nothing.
    await expect(row.getByText("Скачана", { exact: true })).toBeVisible();
    await row.getByRole("radio").check();
    await dialog.getByRole("button", { name: "Сохранить", exact: true }).click();
    await expect(dialog.getByText("Сохранено", { exact: true })).toBeVisible();
    await dialog.getByRole("button", { name: "Закрыть", exact: true }).click();
    const editor = page.getByRole("textbox", { name: "Сообщение агенту" });
    await editor.fill("Dictation:");
    await page.getByRole("button", { name: "Голосовой ввод", exact: true }).click();
    await expect(page.getByRole("status").filter({ hasText: "Запись 0:08" })).toBeVisible({
      timeout: 15_000,
    });
    // The words appear at the caret while the recording goes on, outside the draft itself.
    const preview = editor.locator(".prompt-dictation");
    await expect(preview).not.toBeEmpty({ timeout: 60_000 });
    await page.screenshot({ path: ".flecten/local-voice-live.png" });
    await page.getByRole("button", { name: "Остановить голосовой ввод" }).click();
    // Only the final text belongs to the draft, so the preview must be gone before reading it.
    await expect(page.locator(".voice-glow")).toHaveCount(0, { timeout: 150_000 });
    await expect(preview).toHaveCount(0);
    expect((await editor.innerText()).replace("Dictation:", "").trim()).not.toBe("");
    await page.screenshot({ path: ".flecten/local-voice-real-result.png" });
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

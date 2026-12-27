import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";

const problem = environmentProblem();

test("a new install has no providers and leads to the first one", async () => {
  test.skip(Boolean(problem), problem ?? "");
  const cwd = mkdtempSync(join(tmpdir(), "flecten-e2e-no-providers-"));
  writeFileSync(
    join(cwd, "flecten.config.json"),
    JSON.stringify({ schemaVersion: 4, catalog: { autoRefresh: false } }),
  );
  const keys = Object.keys(process.env).filter((name) => name.endsWith("_API_KEY"));
  const saved = keys.map((name) => [name, process.env[name]] as const);
  for (const name of keys) delete process.env[name];
  const h = await launchApp({ cwd, locale: "ru" });
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Подключите модель", exact: true }).click();
    const settings = page.locator("dialog.settings-dialog");
    const empty = settings.getByRole("region", { name: "Подключите модель", exact: true });
    await expect(empty).toBeVisible();
    await expect(settings.locator(".rail-head .st-count")).toHaveCount(0);
    await empty.getByRole("button", { name: "Anthropic", exact: true }).click();
    await expect(empty).toBeHidden();
    await expect(
      settings.getByRole("textbox", { name: "Ключ API провайдера anthropic", exact: true }),
    ).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    for (const [name, value] of saved) if (value !== undefined) process.env[name] = value;
    await h.close();
    rmSync(cwd, { recursive: true, force: true });
  }
});

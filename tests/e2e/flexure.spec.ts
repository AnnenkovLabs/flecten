import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";

const problem = environmentProblem();

test.describe("flexure theme", () => {
  test.skip(Boolean(problem), problem ?? "");

  test("leads from the sidebar edge to a chat, its calls, the model scale and the places", async () => {
    const h = await launchApp({
      models: {
        "e2e-model": {
          name: "E2E Mock",
          context: 131072,
          output: 4096,
          tools: true,
          reasoning: true,
          reasoningLevels: ["low", "medium", "high"],
        },
      },
      directory: "flecten-e2e-flexure",
      firstCalls: [
        { name: "read", arguments: { path: "README.md" } },
        { name: "read", arguments: { path: "flecten.config.json" } },
      ],
    });
    try {
      const { page } = h;
      await page.evaluate(() => localStorage.setItem("flecten.theme", "flexure"));
      await page.reload();
      await page.setViewportSize({ width: 1480, height: 940 });
      await page.locator(".model-button").click();
      const picked = page.locator('.model-picker [role="option"][aria-selected="true"]');
      await expect(picked).toBeVisible();
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("Enter");
      await expect(picked).toBeHidden();
      await expect(page.locator(".model-button")).toContainText("средний");

      await page.locator("#prompt").fill("Прочитай README");
      await page.keyboard.press("Enter");
      await expect(page.locator("iframe.summary")).toBeVisible({ timeout: 15_000 });

      const side = page.locator(".flexure-side");
      await expect(side.locator(".task-row")).toHaveCount(1);
      await expect(side.locator(".task.is-active")).toHaveCount(1);
      // The series of reads is named once.
      await expect(page.locator(".thread .is-repeat")).toHaveCount(1);

      await side.getByRole("button", { name: "Разделы" }).click();
      await side.locator('.places [data-service="twin"]').click();
      await expect(page.getByTestId("twin-page")).toBeVisible();
      await side.locator(".task-row").first().click();
      await expect(page.getByTestId("twin-page")).toBeHidden();
      await expect(page.locator(".thread")).toBeVisible();

      const edge = page.getByRole("separator", { name: "Свернуть панель проектов" });
      await edge.focus();
      await page.keyboard.press("Enter");
      await expect(side).toHaveAttribute("inert", "");
      await page.getByRole("separator", { name: "Показать панель проектов" }).press("Enter");
      await expect(side).not.toHaveAttribute("inert", "");
      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  });
});

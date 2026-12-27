import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("a server's request stands above the window while its chat is not on screen", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    locale: "en",
    // The first call of an MCP tool only loads its parameters; the second one runs.
    firstCalls: [
      { name: "mcp_demo_ask", arguments: {} },
      { name: "mcp_demo_ask", arguments: {}, turn: 1 },
    ],
    mcp: {
      servers: {
        demo: {
          command: "bun",
          args: [join(repoRoot, "tests/fixtures/mcp-stdio-server.ts")],
          env: { MCP_TEST_ELICIT: "1" },
        },
      },
    },
  });
  try {
    const { page } = h;
    await page.setViewportSize({ width: 1180, height: 640 });
    await page.locator("#prompt").fill("Ask me");
    await page.locator("#prompt").press("Enter");
    const allow = page
      .locator("section.approval.is-docked")
      .getByRole("button", { name: "Allow once" });
    await expect(allow).toBeVisible({ timeout: 20_000 });
    await allow.dispatchEvent("click");
    await page.locator("#tab-terminal").click();
    const above = page.locator(".e-window");
    await expect(above).toContainText("What is your name?");
    await above.locator("input").fill("Ada");
    await hiddenScreenshot(h, test.info().outputPath("above-the-terminal.png"));

    // The same card, with what was typed, waits in the chat.
    await page.locator("#tab-thread").click();
    await expect(above).toHaveCount(0);
    await expect(page.locator(".e-dock input")).toHaveValue("Ada");

    await page.locator("#tab-terminal").click();
    await above.getByRole("button", { name: "Send", exact: true }).click();
    await expect(above).toHaveCount(0);
    await page.locator("#tab-thread").click();
    await expect(page.locator(".thread .answer")).not.toHaveCount(0);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

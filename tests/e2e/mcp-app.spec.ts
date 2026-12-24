import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { type AppHarness, environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

async function snapshot(h: AppHarness, name: string): Promise<void> {
  const sizes: Array<[number, number]> = [
    [1480, 940],
    [1180, 640],
  ];
  for (const [width, height] of sizes) {
    await h.page.setViewportSize({ width, height });
    // Only the thread scrolls; the widget is put in the middle of it for the picture.
    await h.page
      .locator(".mcp-widget")
      .evaluate((node) => node.scrollIntoView({ block: "center" }));
    await hiddenScreenshot(h, test.info().outputPath(`${name}-${width}x${height}.png`));
  }
}

test("an MCP widget renders, asks before it calls a tool, grows and expands without a reload", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    locale: "en",
    // The first call of an MCP tool only loads its parameters; the second one runs.
    firstCalls: [
      { name: "mcp_demo_show_chart", arguments: { title: "Budget" } },
      { name: "mcp_demo_show_chart", arguments: { title: "Budget" }, after: 1 },
    ],
    mcp: {
      servers: {
        demo: { command: "bun", args: [join(repoRoot, "tests/fixtures/mcp-app-server.ts")] },
      },
    },
  });
  try {
    const { page } = h;
    await page.locator("#prompt").fill("Show the budget chart.");
    await page.locator("#prompt").press("Enter");

    const widget = page.locator(".mcp-widget");
    const frame = widget.frameLocator("iframe");
    await expect(frame.locator("#input")).toHaveText("input: Budget", { timeout: 30_000 });
    // The widget stands while the call still waits for the person, then gets the result.
    await page
      .locator("section.approval.is-docked")
      .getByRole("button", { name: "Allow once" })
      .dispatchEvent("click");
    await expect(frame.locator("#result")).toHaveText("result: chart is ready");
    await expect(frame.locator("#network")).toHaveText("network blocked");
    await expect(widget.locator("header")).toContainText("Show chart");

    const box = widget.locator(".box");
    const before = (await box.boundingBox())?.height ?? 0;
    await frame.getByRole("button", { name: "Refresh" }).dispatchEvent("click");
    await expect(widget.getByText("demo wants to run: Refresh chart")).toBeVisible();
    await snapshot(h, "widget-asks");
    await widget.getByRole("button", { name: "Allow", exact: true }).dispatchEvent("click");
    await expect(frame.locator("#rows")).toContainText("refreshed for the week");
    await expect
      .poll(async () => (await box.boundingBox())?.height ?? 0)
      .toBeGreaterThan(before + 60);

    await frame.getByRole("button", { name: "Count 0" }).dispatchEvent("click");
    await widget.getByRole("button", { name: "Expand" }).dispatchEvent("click");
    await expect(widget.getByRole("dialog")).toBeVisible();
    await expect(frame.getByRole("button", { name: "Count 1" })).toBeVisible();
    await snapshot(h, "widget-expanded");
    await widget.getByRole("button", { name: "Close" }).dispatchEvent("click");
    await expect(frame.getByRole("button", { name: "Count 1" })).toBeVisible();
    await expect(widget.getByRole("dialog")).toHaveCount(0);

    // The call keeps its row in the trace, under its human name.
    for (const summary of await page.locator(".run-summary").all())
      await summary.dispatchEvent("click");
    await page
      .getByRole("button", { name: /Show chart · Demo/ })
      .last()
      .dispatchEvent("click");
    await snapshot(h, "widget-and-call");
  } finally {
    await h.close();
  }
});

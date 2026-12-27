import { expect, test } from "@playwright/test";
import { launchApp, README_MARKER } from "./fixtures";

const MARKER_TITLE = "Fixture marker ships in the readme";
const HEADING_TITLE = "Heading names the test harness";
const SUMMARY = "Two documentation defects, none of them blocks the change.";

/**
 * The mock model gives this one answer to every request of a review. Each agent reads only
 * its own fields, so the same object serves the scope suggester, the reviewers, the verifiers
 * and the judge.
 */
const ANSWER = JSON.stringify({
  areas: [{ title: "Project readme", paths: ["README.md"], reason: "The only document here." }],
  lenses: [{ title: "Wording", instructions: "Flag unclear or misleading sentences." }],
  sessions: [],
  findings: [
    {
      title: MARKER_TITLE,
      severity: "high",
      confidence: 100,
      file: "README.md",
      startLine: 3,
      evidence: README_MARKER,
      body: "The marker line documents a test fixture instead of the product.",
      suggestion: "Replace the marker with a short project description.",
    },
    {
      title: HEADING_TITLE,
      severity: "medium",
      confidence: 75,
      file: "README.md",
      startLine: 1,
      evidence: "# Flecten E2E",
      body: "Readers expect the product name in the first heading.",
    },
  ],
  reviewed: ["README.md"],
  skipped: [],
  decisions: [],
  summary: SUMMARY,
});

test("suggested scopes arrive on their own; findings are dismissed or handed to an agent", async () => {
  const h = await launchApp({ reply: ANSWER, firstCalls: [], locale: "en" });
  try {
    const { page } = h;
    await page.locator(".side-action--review").click();
    const panel = page.locator("section.review-panel");
    await expect(panel).toBeVisible();
    // The fixture project is not a git repository: the change rail is not offered at all.
    await expect(panel.getByRole("radio", { name: "Agent picks", exact: true })).toBeVisible();
    await expect(panel.getByRole("radio", { name: "Recent changes", exact: true })).toHaveCount(0);

    // Opening the tab starts the suggester: no button to press.
    const area = panel.locator("button.review-tile").filter({ hasText: "Project readme" });
    await expect(area).toBeVisible({ timeout: 60_000 });
    await area.click();
    await expect(area).toHaveAttribute("aria-pressed", "true");
    const lens = panel.locator(".review-suggested-lens").filter({ hasText: "Wording" });
    await lens.getByRole("button", { name: "Save lens", exact: true }).click();
    await expect(panel.locator(".review-own-lens")).toContainText("Wording");

    await panel.getByRole("button", { name: "Start review", exact: true }).click();
    const findings = panel.locator("article.review-finding");
    await expect(findings).toHaveCount(2, { timeout: 60_000 });
    const marker = findings.filter({ hasText: MARKER_TITLE });
    await expect(marker.locator("button.review-link")).toHaveText("README.md:3");
    await expect(marker.locator("pre.review-evidence")).toContainText(README_MARKER);
    // The mock model says it read the file but never opened it, and only an opened file counts.
    await expect(panel.locator(".review-coverage")).toContainText("Files read: 0 of 1");

    const heading = findings.filter({ hasText: HEADING_TITLE });
    await heading.getByRole("button", { name: "Intended", exact: true }).click();
    await expect(findings).toHaveCount(1);
    await expect(
      panel.locator("button.review-fold").filter({ hasText: "Dismissed findings" }),
    ).toHaveAttribute("aria-expanded", "false");

    await panel.getByRole("button", { name: "Review history", exact: true }).click();
    const saved = panel.locator("li.review-history-item button.review-choice");
    await expect(saved).toHaveCount(1);
    await expect(saved.locator(".review-choice-title")).toHaveText("Project readme");
    await saved.click();
    await expect(findings).toHaveCount(1);

    await marker.getByRole("button", { name: "Fix with agent", exact: true }).click();
    await expect(panel).toBeHidden();
    await expect(page.locator(".thread")).toContainText(MARKER_TITLE);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("a swarm picked from the settings toggle ends with the judge's summary", async () => {
  const h = await launchApp({ reply: ANSWER, firstCalls: [], locale: "en" });
  try {
    const { page } = h;
    await page.locator(".side-action--review").click();
    const panel = page.locator("section.review-panel");
    const area = panel.locator("button.review-tile").filter({ hasText: "Project readme" });
    await area.click({ timeout: 60_000 });
    await expect(area).toHaveAttribute("aria-pressed", "true");
    await panel.getByRole("button", { name: "Review settings", exact: true }).click();
    await panel.getByRole("radio", { name: "Swarm", exact: true }).click();
    await panel.getByRole("button", { name: "Start review", exact: true }).click();

    await expect(panel.locator(".review-summary-text")).toHaveText(SUMMARY, { timeout: 90_000 });
    await expect(panel.locator("article.review-finding")).toHaveCount(2);
    expect(await panel.locator(".review-job").count()).toBeGreaterThan(2);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

import { mkdir, readdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { AgentEvent } from "../../ui/src/lib/agent-protocol";
import { type ElectronApplication, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

async function emit(app: ElectronApplication, events: AgentEvent[]): Promise<void> {
  await app.evaluate(({ BrowserWindow }, payload) => {
    const contents = BrowserWindow.getAllWindows()[0]?.webContents;
    for (const event of payload) contents?.send("agent:event", event);
  }, events);
}

const CASES = [
  {
    kind: "billing",
    code: "provider_limit",
    limit: "billing" as const,
    providerCode: "insufficient_credits",
    status: 402,
    message: "402 payment_required: Your account balance is $0.00. Add credits to continue.",
  },
  {
    kind: "auth",
    code: "provider_failed",
    providerCode: "authentication_error",
    status: 401,
    message: "401 authentication_error: Incorrect API key provided (sk-proj-***).",
  },
  {
    kind: "permission",
    code: "provider_failed",
    providerCode: "permission_error",
    status: 403,
    message: "403 permission_error: Your organization does not have access to this model.",
  },
  {
    kind: "not_found",
    code: "provider_failed",
    providerCode: "not_found_error",
    status: 404,
    message: "404 not_found_error: The model `gpt-5.9-preview` does not exist.",
  },
  {
    kind: "content_policy",
    code: "provider_failed",
    providerCode: "content_policy_violation",
    status: 400,
    message: "400 content_policy_violation: Request rejected by the provider safety filter.",
  },
  {
    kind: "invalid_request",
    code: "invalid_input",
    providerCode: "invalid_request_error",
    status: 400,
    message:
      "400 invalid_request_error: Unsupported parameter `temperature` for this reasoning model.",
  },
  {
    kind: "context_length",
    code: "context_overflow",
    providerCode: "context_length_exceeded",
    status: 413,
    message: "413 context_length_exceeded: Input tokens (218,400) exceed model window (200,000).",
  },
] as const;

test("renders dedicated mascot error cards for every non-retryable error category", async () => {
  const harness = await launchApp({ reply: "Готово, проверяю статус." });
  const { page, app, cwd } = harness;
  const outDir = process.env.FLECTEN_ERROR_CARDS_SHOTS_DIR;
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1480, height: 940 });
    const prompt = page.locator("#prompt");
    await expect(prompt).toBeVisible();
    await prompt.fill("Проверь работу карточек ошибок");
    await prompt.press("Enter");
    await expect(page.getByRole("button", { name: /Остановка|Stop/i })).toBeHidden({
      timeout: 15_000,
    });

    const sessions = await readdir(join(cwd, ".flecten/sessions"), { withFileTypes: true });
    const sessionId = sessions.find((entry) => entry.isDirectory())?.name;
    if (!sessionId) throw new Error("No session created");

    if (outDir) await mkdir(outDir, { recursive: true });

    for (const entry of CASES) {
      await emit(app, [
        {
          type: "error",
          sessionId,
          code: entry.code,
          providerCode: entry.providerCode,
          status: entry.status,
          ...("limit" in entry ? { limit: entry.limit } : {}),
          message: entry.message,
        },
      ]);
      const card = page.locator(`.error-card[data-error-kind="${entry.kind}"]`).last();
      await expect(card).toBeVisible();
      await card.evaluate((el) => el.scrollIntoView({ block: "center", behavior: "instant" }));
      await expect(card.locator(".mascot-img")).toBeVisible();
      if (outDir) {
        await page.waitForTimeout(80);
        await card.screenshot({
          path: join(outDir, `card-${entry.kind}.png`),
          animations: "disabled",
        });
      }
    }

    if (outDir) {
      await hiddenScreenshot(harness, join(outDir, "full-1480x940.png"));
      await page.setViewportSize({ width: 1180, height: 640 });
      await page.waitForTimeout(150);
      await hiddenScreenshot(harness, join(outDir, "full-1180x640.png"));
    }
  } finally {
    await harness.close();
  }
});

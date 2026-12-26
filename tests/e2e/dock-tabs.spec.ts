import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";

const LONG = "src/components/invoice-reconciliation-summary-table.ts";

function prepare(cwd: string): void {
  for (const [path, text] of [
    ["src/app.ts", "export const app = 1;\n"],
    ["tests/app.ts", "export const check = 2;\n"],
    [LONG, "export const table = 3;\n"],
    [
      ".atlas/release-plan.md",
      "---\ntitle: Release plan\ncreated: 2026-01-01\nupdated: 2026-01-01\n---\nShip it.\n",
    ],
  ] as const) {
    mkdirSync(join(cwd, path, ".."), { recursive: true });
    writeFileSync(join(cwd, path), text);
  }
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=e2e", "-c", "user.email=e2e@example.test", ...args], {
      cwd,
    });
  git("init", "-q");
  git("add", "src", "tests");
  git("commit", "-qm", "start");
}

test("the right panel keeps tabs of the project in both layouts", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  test.setTimeout(360_000);
  const shots = process.env.DOCK_SHOTS;
  const h = await launchApp({ locale: "en", reply: "Done." });

  try {
    const { page } = h;
    prepare(h.cwd);
    const shot = async (name: string): Promise<void> => {
      // Menus and the panel fade in; a picture mid-way says nothing.
      await page.waitForTimeout(400);
      await page.screenshot({
        path: shots ? join(shots, `${name}.png`) : test.info().outputPath(`${name}.png`),
      });
    };
    const resize = async (width: number, height: number): Promise<void> => {
      await h.app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
        { width, height },
      );
      await page.setViewportSize({ width, height });
    };
    const bar = page.getByTestId("right-dock-bar");
    const tabs = bar.locator("[data-dock-tab]");
    const header = page.locator('[data-harness-region="header"]');
    const search = page.getByRole("combobox", { name: "Open a file, chat or page" });
    const send = async (text: string): Promise<void> => {
      await page.locator("#prompt").fill(text);
      await page.locator("#prompt").press("Enter");
      await expect(page.locator(".run-check").first()).toBeVisible();
    };
    const openByName = async (query: string, option: RegExp): Promise<void> => {
      await page.keyboard.press("Control+t");
      await search.fill(query);
      await page.getByRole("option", { name: option }).first().click();
    };

    await resize(1480, 940);
    await send("Plan the release.");
    await page.keyboard.press("Control+n");
    await send("Check the invoices.");
    await page.getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menuitem", { name: "Conversation and panel side by side" }).click();
    await expect(tabs).toHaveCount(1);

    for (const size of [
      { width: 1480, height: 940 },
      { width: 1180, height: 640 },
    ]) {
      const at = String(size.width);
      await resize(size.width, size.height);
      // At 1180 the panel stands beside the conversation only without the sidebar.
      if (size.width < 1480) await page.keyboard.press("Control+b");
      await expect(bar).toBeVisible();

      // Empty panel.
      await bar.locator("[data-dock-tab] [role=tab]").first().focus();
      while ((await tabs.count()) > 0 && (await bar.isVisible()))
        await page.keyboard.press("Control+w");
      await header.getByRole("button", { name: "Show right panel" }).click();
      await expect(search).toBeFocused();
      await expect(page.getByRole("option", { name: /Release plan/ })).toBeVisible();
      await shot(`launcher-empty-${at}`);

      // Keyboard: a few letters and Enter.
      await search.fill("app");
      await expect(page.getByRole("option", { name: /app\.ts src/ })).toBeVisible();
      await page.getByRole("option", { name: /app\.ts src/ }).click();
      await expect(tabs).toHaveCount(1);

      // The menu under "+" with a query.
      await bar.getByRole("button", { name: "New tab" }).click();
      await expect(search).toBeFocused();
      await search.fill("a");
      await expect(page.getByRole("option", { name: /app\.ts tests/ })).toBeVisible();
      await shot(`launcher-menu-${at}`);
      await search.press("Escape");
      await expect(search).toHaveCount(0);

      await openByName("app", /app\.ts tests/);
      await openByName("invoice", /invoice-reconciliation/);
      await openByName("release", /Release plan/);
      await openByName("plan", /Plan the release/);
      await openByName("changes", /^Changes/);
      await openByName("git", /^Git/);
      await expect(tabs).toHaveCount(7);
      await expect(bar.locator(".dock-tab-detail")).toHaveText(["src", "tests"]);
      await expect(bar.getByRole("button", { name: "New tab" })).toBeInViewport();
      await shot(`tabs-overflow-${at}`);

      // Unsaved edits mark their tab.
      const first = tabs.first().getByRole("tab");
      await first.click();
      await page.locator(".monaco-editor .view-lines:visible").first().click();
      await page.keyboard.type("// edited");
      await expect(tabs.first()).toHaveClass(/is-unsaved/);
      // The header's own button leaves with its row; an off-screen window is slow about it.
      await expect(page.locator(".new-tab")).toHaveCount(1);
      // The browser keys reach the row from inside the editor too.
      await page.keyboard.press("Control+t");
      await expect(search).toBeFocused();
      await search.press("Escape");
      await page.locator("#prompt").click();
      await shot(`tabs-unsaved-${at}`);

      await tabs.nth(2).click({ button: "right" });
      await expect(page.getByRole("menuitem", { name: "Close others" })).toBeVisible();
      await shot(`context-menu-${at}`);
      await page.keyboard.press("Escape");

      // Browser keys; Ctrl+W never closes the window.
      await tabs.nth(1).getByRole("tab").click();
      await tabs.nth(1).getByRole("tab").focus();
      await page.keyboard.press("Control+w");
      await expect(tabs).toHaveCount(6);
      await page.keyboard.press("Control+Shift+T");
      await expect(tabs).toHaveCount(7);
      const active = bar.getByRole("tab", { selected: true });
      const before = await active.getAttribute("id");
      await page.keyboard.press("Control+Tab");
      await expect(active).not.toHaveAttribute("id", before ?? "");
      await page.keyboard.press("Control+Shift+Tab");
      await expect(active).toHaveAttribute("id", before ?? "");

      // Focus layout: the same tabs stand in the header.
      await tabs.nth(1).getByRole("tab").click();
      await header.getByRole("button", { name: "Switch to tabbed view" }).click();
      const items = header.locator(".panel-item");
      // Changes and Git are panels of the chat there; the other five are item tabs.
      await expect(items).toHaveCount(5);
      await shot(`focus-five-${at}`);
      while ((await items.count()) > 3) {
        const last = items.last();
        await last.hover();
        await last.getByRole("button", { name: /^Close / }).click();
      }
      await items.nth(1).getByRole("tab").click();
      await items.nth(2).hover();
      await shot(`focus-three-${at}`);
      await header.getByRole("button", { name: "New tab" }).click();
      await expect(search).toBeFocused();
      await shot(`focus-menu-${at}`);
      await search.press("Escape");
      await header.getByRole("tab", { name: "Conversation" }).click();
      await page.getByRole("button", { name: "More", exact: true }).click();
      await page.getByRole("menuitem", { name: "Conversation and panel side by side" }).click();
      await expect(tabs).toHaveCount(3 + 2);
    }

    // The row survives a reload, before and after the lists arrive.
    await resize(1480, 940);
    await page.keyboard.press("Control+b");
    await openByName("plan", /Plan the release/);
    // Unsaved edits hold back a reload, so they are saved first.
    const edited = bar.locator('[data-dock-tab="file:src/app.ts"]');
    await edited.getByRole("tab").click();
    await page.locator(".monaco-editor .view-lines:visible").first().click();
    await page.keyboard.press("Control+s");
    await expect(edited).not.toHaveClass(/is-unsaved/);
    const kept = await tabs.evaluateAll((nodes) =>
      nodes.map((node) => node.getAttribute("data-dock-tab")),
    );
    await page.reload();
    await page.waitForTimeout(3000);
    await expect(bar).toBeVisible();
    expect(
      await tabs.evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-dock-tab"))),
    ).toEqual(kept);

    // The sidebar opens a chat beside the open one.
    const planTab = bar.getByRole("tab", { name: /Plan the release/ });
    await planTab.focus();
    await page.keyboard.press("Delete");
    await expect(planTab).toHaveCount(0);
    const row = page.locator(".task-row", { hasText: "Plan the release" });
    await row.click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Open beside" })).toBeVisible();
    await shot("open-beside-1480");
    await page.getByRole("menuitem", { name: "Open beside" }).click();
    await expect(planTab).toBeVisible();
    await planTab.focus();
    await page.keyboard.press("Delete");
    await row.click({ modifiers: ["Control"] });
    await expect(planTab).toBeVisible();

    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("a second chat, a terminal and a page work beside the conversation", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  test.setTimeout(240_000);
  const shots = process.env.DOCK_SHOTS;
  // A login shell with first-run questions of its own would eat what the test types.
  process.env.SHELL = "/bin/bash";
  const h = await launchApp({
    locale: "en",
    reply: "Done.",
    firstCalls: [{ name: "task", arguments: { agent: "explore", prompt: "Read README.md." } }],
  });

  try {
    const { page } = h;
    prepare(h.cwd);
    const resize = async (width: number, height: number): Promise<void> => {
      await h.app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
        { width, height },
      );
      await page.setViewportSize({ width, height });
    };
    /** The same tab in both supported sizes; the sidebar gives way at the small one. */
    const shot = async (
      name: string,
      shown = page.getByTestId("right-dock-bar"),
    ): Promise<void> => {
      for (const [width, height] of [
        [1180, 640],
        [1480, 940],
      ] as const) {
        await resize(width, height);
        const sidebar = width < 1480 ? "Collapse projects panel" : "Show projects panel";
        const toggle = page.getByRole("button", { name: sidebar });
        if (await toggle.isVisible()) await toggle.click();
        await expect(shown).toBeVisible();
        await page.waitForTimeout(500);
        const file = `${name}-${width}.png`;
        await page.screenshot({
          path: shots ? join(shots, file) : test.info().outputPath(file),
        });
      }
    };
    const bar = page.getByTestId("right-dock-bar");
    const active = bar.getByRole("tab", { selected: true });
    const search = page.getByRole("combobox", { name: "Open a file, chat or page" });
    const open = async (query: string, option: RegExp): Promise<void> => {
      await bar.getByRole("button", { name: "New tab" }).click();
      await search.fill(query);
      await page.getByRole("option", { name: option }).first().click();
    };

    await page.emulateMedia({ reducedMotion: "reduce" });
    await resize(1480, 940);
    await page.locator("#prompt").fill("Plan the release.");
    await page.locator("#prompt").press("Enter");
    const main = page.locator(".thread-surface");
    await expect(main.getByText("Done.").first()).toBeVisible();
    await page.getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menuitem", { name: "Conversation and panel side by side" }).click();

    // A new chat answers in its own tab and leaves the conversation as it was.
    await open("", /^New chat/);
    const side = page.locator("[data-side-chat]");
    const prompt = side.getByRole("textbox").last();
    await expect(prompt).toBeFocused();
    await page.keyboard.type("Check the invoices.");
    await page.keyboard.press("Enter");
    await expect(side.getByText("Done.").first()).toBeVisible();
    await expect(side.getByText("Check the invoices.").first()).toBeVisible();
    await expect(main.getByText("Check the invoices.")).toHaveCount(0);
    await expect(page.locator(".task-row")).toHaveCount(2);
    await shot("chat");

    // Its subagent opens as a tab of its own.
    await side.locator(".run-summary").first().click();
    await side.locator(".action-content.is-subagent:visible").first().click();
    await expect(page.locator(".subagent-pane")).toContainText("README.md");
    await shot("chat-subagent");

    await open("", /^New terminal/);
    const terminal = page.locator(".terminal-tab .terminal-host");
    await terminal.locator(".xterm-helper-textarea").focus();
    await page.keyboard.type("printf 'BESIDE_%s\\n' OK");
    await page.keyboard.press("Enter");
    await expect(terminal).toContainText("BESIDE_OK");
    await shot("terminal");

    // A page is written from its tab.
    await open("release", /Release plan/);
    const text = page.locator(".atlas-tab .cm-content, .atlas-tab [contenteditable=true]").last();
    await text.click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type(" Tell the team.");
    await shot("atlas");
    await page.locator("#prompt").click();
    await expect
      .poll(() => readFileSync(join(h.cwd, ".atlas/release-plan.md"), "utf8"))
      .toContain("Tell the team.");

    // The chat kept its place while other tabs were in front.
    await bar.getByRole("tab", { name: /Check the invoices|New chat/ }).click();
    await expect(active).toContainText(/Check the invoices|New chat/);
    await expect(side.getByText("Done.").first()).toBeVisible();

    // Over the full width every terminal stands in the list of one page.
    const header = page.locator('[data-harness-region="header"]');
    await header.getByRole("button", { name: "Switch to tabbed view" }).click();
    await expect(header.locator('[data-tab^="terminal:"]')).toHaveCount(0);
    await header.getByRole("button", { name: "New tab" }).click();
    await page.getByRole("option", { name: /^New terminal/ }).click();
    const list = page.locator("#pane-terminal .term-rail");
    await expect(list.locator(".term-tab-row")).toHaveCount(2);
    await expect(header.getByRole("tab", { name: "Terminal" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await page.locator("#pane-terminal").getByRole("button", { name: "New terminal" }).click();
    await expect(list.locator(".term-tab-row")).toHaveCount(3);
    const [first, second] = await list
      .locator(".term-tab-row")
      .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().top));
    expect(second).toBeGreaterThan(first ?? 0);
    await list.locator(".term-tab-select").first().click();
    await expect(page.locator("#pane-terminal .term-viewport:not([hidden])")).toContainText(
      "BESIDE_OK",
    );
    // Printed in the narrow tab, the command reads as one line here.
    await expect(
      page.locator("#pane-terminal .term-viewport:not([hidden]) .xterm-rows > div").first(),
    ).toContainText("$ printf 'BESIDE_%s\\n' OK");
    await shot("terminal-page", list);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("Ctrl+Shift+T brings back Git closed over the full width", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({ locale: "en", reply: "Done." });
  try {
    const { page } = h;
    prepare(h.cwd);
    await page.locator("#prompt").fill("Hello");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator(".run-check").first()).toBeVisible();
    const git = page.locator('[data-harness-region="header"]').getByRole("tab", { name: "Git" });
    await page.keyboard.press("Control+t");
    await page.getByRole("combobox", { name: "Open a file, chat or page" }).fill("git");
    await page.keyboard.press("Enter");
    await expect(git).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("Control+w");
    await expect(git).toHaveCount(0);
    await page.keyboard.press("Control+Shift+T");
    await expect(git).toHaveAttribute("aria-selected", "true");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("tabs come back after a restart only with the setting on", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  test.setTimeout(240_000);
  const directory = mkdtempSync(join(tmpdir(), "flecten-tabs-"));
  const first = await launchApp({ locale: "en", userData: join(directory, "profile") });
  const tab = (page: Page) =>
    page
      .locator('[data-harness-region="header"], [data-testid="right-dock-bar"]')
      .getByRole("tab", { name: /README\.md/ });
  // The row belongs to a conversation; the start screen has none.
  const talk = async (page: Page): Promise<void> => {
    await page.locator("#prompt").fill("Hello");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator(".run-check").first()).toBeVisible();
  };
  const open = async (page: Page): Promise<void> => {
    await page.keyboard.press("Control+t");
    await page.getByRole("combobox", { name: "Open a file, chat or page" }).fill("README");
    await page
      .getByRole("option", { name: /README\.md/ })
      .first()
      .click();
    await expect(tab(page)).toBeVisible();
  };
  const again = () =>
    launchApp({ locale: "en", cwd: first.cwd, userData: join(directory, "profile") });
  let h = first;
  try {
    await talk(h.page);
    await open(h.page);
    await h.app.close();
    h = await again();
    await talk(h.page);
    await expect(tab(h.page)).toHaveCount(0);
    await open(h.page);
    await h.page.getByRole("button", { name: "Settings", exact: true }).click();
    const keep = h.page.getByRole("checkbox", { name: "Reopen tabs after a restart" });
    await h.page.locator("label", { has: keep }).click();
    await expect(keep).toBeChecked();
    await h.page.screenshot({ path: test.info().outputPath("setting.png") });
    await h.app.close();
    h = await again();
    await talk(h.page);
    await expect(tab(h.page)).toBeVisible();
  } finally {
    if (h !== first) await h.close();
    await first.close();
    rmSync(directory, { recursive: true, force: true });
  }
});

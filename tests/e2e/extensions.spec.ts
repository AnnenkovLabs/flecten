import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, test } from "@playwright/test";
import { chooseSelect, selectOptions } from "./custom-select";
import { type AppHarness, environmentProblem, launchApp } from "./fixtures";

async function snapshot(h: AppHarness, name: string): Promise<void> {
  const sizes: Array<[number, number]> = [
    [1480, 940],
    [1180, 640],
  ];
  for (const [width, height] of sizes) {
    await h.app.evaluate(
      ({ BrowserWindow }, size: [number, number]) =>
        BrowserWindow.getAllWindows()[0]?.setContentSize(size[0], size[1]),
      [width, height] as [number, number],
    );
    await h.page.setViewportSize({ width, height });
    await h.page.evaluate(() => document.fonts.ready.then(() => true));
    const overflow = await h.page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(overflow).toBe(false);
    await h.page.screenshot({
      path: test.info().outputPath(`${name}-${width}x${height}.png`),
      animations: "disabled",
    });
  }
}

test("settings expose modules without the retired plugin section", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp();
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await expect(dialog.getByRole("button", { name: "Плагины", exact: true })).toHaveCount(0);
    await dialog.getByRole("button", { name: "Модули", exact: true }).click();
    await dialog.getByRole("button", { name: "Установленные", exact: false }).click();
    await expect(dialog.getByRole("button", { name: "Выбрать папку", exact: true })).toBeVisible();
    await snapshot(h, "modules-without-plugins");
    const search = dialog.getByLabel("Поиск по разделам и полям", { exact: true });
    await search.fill("Плагины");
    await expect(dialog.getByRole("button", { name: "Плагины", exact: true })).toHaveCount(0);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("MCP and hooks settings expose typed controls at both viewport sizes", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp();
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    await page.getByRole("button", { name: "MCP", exact: true }).click();
    await expect(
      page.getByRole("textbox", { name: "Поиск или ссылка, команда, конфиг" }),
    ).toBeVisible();
    await snapshot(h, "mcp-settings");
    await page.getByRole("button", { name: "Автоматические действия", exact: true }).click();
    await expect(page.getByLabel("Когда")).toHaveAttribute("value", "preToolUse");
    const events = await selectOptions(page.getByLabel("Когда"));
    await expect(events.and(page.locator('[data-value="permission"]'))).toHaveCount(1);
    await expect(events.and(page.locator('[data-value="toolBatch"]'))).toHaveCount(1);
    await page.keyboard.press("Escape");
    await snapshot(h, "hook-settings");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

/** The smallest Streamable HTTP server with one tool that only reads. */
async function toolServer() {
  const results: Record<string, unknown> = {
    initialize: {
      protocolVersion: "2025-06-18",
      capabilities: { tools: {} },
      serverInfo: { name: "demo", version: "1.0.0" },
    },
    "tools/list": {
      tools: [
        {
          name: "find_notes",
          description: "Find notes",
          inputSchema: { type: "object" },
          annotations: { readOnlyHint: true },
        },
      ],
    },
    ping: {},
  };
  const server = createServer((request, response) => {
    if (request.method !== "POST") return void response.writeHead(405).end();
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      const { id, method } = JSON.parse(body) as { id?: number | string; method: string };
      if (id === undefined) return void response.writeHead(202).end();
      const result = results[method];
      const answer = result ? { result } : { error: { code: -32601, message: "Method not found" } };
      response
        .writeHead(200, { "content-type": "application/json" })
        .end(JSON.stringify({ jsonrpc: "2.0", id, ...answer }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return { server, host: `127.0.0.1:${(server.address() as AddressInfo).port}` };
}

test("an MCP server is added from a pasted command, tuned and removed", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const { server, host } = await toolServer();
  const h = await launchApp();
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await dialog.getByRole("button", { name: "MCP", exact: true }).click();
    await dialog
      .getByRole("textbox", { name: "Поиск или ссылка, команда, конфиг" })
      .fill(`claude mcp add --transport http demo http://${host}/mcp`);
    await expect(dialog.getByText(`Подключается к ${host}`)).toBeVisible();
    await dialog.getByRole("button", { name: "Подключить", exact: true }).click();
    await expect(dialog.getByRole("heading", { name: "demo" })).toBeFocused();
    const tool = dialog.getByRole("combobox", { name: "find_notes" });
    await expect(dialog.getByText("Включено 1 из 1")).toBeVisible();
    await chooseSelect(tool, "off");
    await expect(dialog.getByText("Включено 0 из 1")).toBeVisible();
    await dialog.getByRole("button", { name: "Удалить сервер", exact: true }).click();
    await dialog
      .locator(".st-confirm")
      .getByRole("button", { name: "Удалить сервер", exact: true })
      .click();
    await expect(
      dialog.getByRole("textbox", { name: "Поиск или ссылка, команда, конфиг" }),
    ).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
    server.close();
  }
});

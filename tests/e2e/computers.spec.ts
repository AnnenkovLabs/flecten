import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer as createHttp } from "node:http";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, test } from "@playwright/test";
import { setProjectTrust } from "../../shared/project-index.cjs";
import { type AppHarness, environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const problem = environmentProblem();
test.skip(problem !== undefined, problem);
test.skip(process.platform === "win32", "The second computer is a POSIX daemon");

const agent = join(repoRoot, "dist/flecten-agent");

async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  await new Promise((resolve) => server.close(resolve));
  if (!address || typeof address === "string") throw new Error("No free port");
  return address.port;
}

/** A second Flecten with its own profile and folder: another computer, as far as the app can tell. */
async function secondComputer(root: string, h: AppHarness, model?: string) {
  const profile = join(root, "studio-profile");
  const shop = join(root, "shop");
  const port = await freePort();
  mkdirSync(join(profile, "remote"), { recursive: true });
  mkdirSync(shop, { recursive: true });
  writeFileSync(join(shop, "README.md"), "# Shop\n");
  writeFileSync(
    join(profile, "remote", "config.json"),
    JSON.stringify({ enabled: true, port, keepAwake: false, cloudflare: { mode: "off" } }),
  );
  const config = join(profile, "flecten.config.json");
  const settings = JSON.parse(readFileSync(join(h.cwd, "flecten.config.json"), "utf8"));
  if (model) settings.providers.e2e.baseUrl = model;
  writeFileSync(config, JSON.stringify(settings));
  setProjectTrust(profile, shop, "trusted");
  const env = {
    ...process.env,
    FLECTEN_CONFIG: config,
    FLECTEN_PROFILE: profile,
    FLECTEN_SECRET_BACKEND: "file",
    FLECTEN_SKIP_ONBOARDING: "1",
    FLECTEN_TWIN_HOME: join(root, "studio-twin"),
    FLECTEN_UI_DIR: join(repoRoot, "ui/dist"),
    HOME: join(root, "studio-home"),
  };
  const host = (...args: string[]) =>
    execFileSync(agent, ["host", ...args, "--profile", profile], { env, encoding: "utf8" });
  let child: ChildProcess | undefined;
  const start = async () => {
    child = spawn(agent, ["host", "start", "--profile", profile, "--retain", "always"], {
      env,
      stdio: "ignore",
    });
    await expect
      .poll(
        async () => (await fetch(`http://127.0.0.1:${port}/api/session`).catch(() => null))?.status,
        {
          timeout: 20_000,
        },
      )
      .toBe(401);
  };
  const stop = async () => {
    const running = child;
    child = undefined;
    if (!running || running.exitCode !== null) return;
    const gone = new Promise((resolve) => running.once("exit", resolve));
    running.kill("SIGTERM");
    await gone;
  };
  await start();
  const [code] = host("remote", "pair").split("\n");
  return { link: `http://127.0.0.1:${port}/pair#code=${code}`, start, stop };
}

/** Adds the second computer through the settings and names it. */
async function addStudio(h: AppHarness, link: string) {
  await h.page.getByRole("button", { name: "Settings", exact: true }).click();
  const settings = h.page.locator("dialog.settings-dialog");
  await expect(settings).toHaveAttribute("aria-busy", "false");
  await settings.getByRole("button", { name: "Computers", exact: true }).click();
  await settings.getByLabel("Link from the other computer").fill(link);
  await settings.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(settings.getByText("Online", { exact: true })).toBeVisible({ timeout: 20_000 });
  await settings.getByRole("button", { name: /^Actions: / }).click();
  await h.page.getByRole("menuitem", { name: "Rename" }).click();
  await settings.getByLabel("Name", { exact: true }).fill("studio");
  await h.page.keyboard.press("Enter");
  await expect(settings.getByText("studio", { exact: true })).toBeVisible();
  await h.page.keyboard.press("Escape");
}

test("a chat runs on another computer, survives a lost connection and stays apart from this one", async () => {
  const info = test.info();
  test.setTimeout(180_000);
  const root = mkdtempSync(join(tmpdir(), "flecten-e2e-computers-"));
  const h = await launchApp({ locale: "en", reply: "Checked the shop.", firstCalls: [] });
  const shot = async (name: string) => {
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.page.setViewportSize({ width, height });
      await hiddenScreenshot(h, info.outputPath(`${name}-${width}.png`));
    }
  };
  let studio: Awaited<ReturnType<typeof secondComputer>> | undefined;
  try {
    studio = await secondComputer(root, h);
    await h.page.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = h.page.locator("dialog.settings-dialog");
    await expect(settings).toHaveAttribute("aria-busy", "false");
    await settings.getByRole("button", { name: "Computers", exact: true }).click();
    await shot("add");
    await settings.getByLabel("Link from the other computer").fill(studio.link);
    await settings.getByRole("button", { name: "Connect", exact: true }).click();
    await expect(settings.getByText("Online", { exact: true })).toBeVisible({ timeout: 20_000 });
    await settings.getByRole("button", { name: /^Actions: / }).click();
    await shot("menu");
    await h.page.getByRole("menuitem", { name: "Rename" }).click();
    await settings.getByLabel("Name", { exact: true }).fill("studio");
    await h.page.keyboard.press("Enter");
    await expect(settings.getByText("studio", { exact: true })).toBeVisible();
    await shot("connected");
    await h.page.keyboard.press("Escape");

    const sidebar = h.page.locator("[data-harness-region='sidebar']");
    const shop = sidebar.locator(".project-group", { hasText: "shop" });
    await expect(shop).toBeVisible();
    await shot("sidebar");
    await shop.getByRole("button", { name: "New task in shop" }).click({ force: true });
    await expect(h.page.getByRole("button", { name: "shop, studio" })).toBeVisible();
    await shot("start");
    const composer = h.page.getByRole("textbox", { name: /message|task/i }).last();
    await composer.fill("Check the shop");
    await composer.press("Enter");
    await expect(h.page.getByText("Checked the shop.").first()).toBeVisible({ timeout: 30_000 });
    await shot("chat");

    await studio.stop();
    await expect(h.page.getByText(/is out of reach/)).toBeVisible({ timeout: 20_000 });
    await expect(h.page.getByText("Checked the shop.").first()).toBeVisible();
    await shot("offline");
    await studio.start();
    await expect(h.page.getByText(/is out of reach/)).toHaveCount(0, { timeout: 40_000 });
    await composer.fill("Once more");
    await composer.press("Enter");
    await expect(h.page.getByText("Checked the shop.")).toHaveCount(2, { timeout: 30_000 });
    await shot("back");
  } finally {
    await studio?.stop();
    await h.close();
    rmSync(root, { recursive: true, force: true });
  }
});

test("a chat moves to another computer with its uncommitted work and comes back", async () => {
  const info = test.info();
  test.setTimeout(180_000);
  const root = mkdtempSync(join(tmpdir(), "flecten-e2e-move-"));
  const h = await launchApp({ locale: "en", reply: "Checked the shop.", firstCalls: [] });
  const shot = async (name: string) => {
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.page.setViewportSize({ width, height });
      await hiddenScreenshot(h, info.outputPath(`${name}-${width}.png`));
    }
  };
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=E2E", "-c", "user.email=e2e@example.com", ...args], {
      cwd,
      encoding: "utf8",
    });
  let studio: Awaited<ReturnType<typeof secondComputer>> | undefined;
  try {
    // Everything the fixture put here stays out of the repository.
    git(h.cwd, "init", "-q", "-b", "main");
    writeFileSync(join(h.cwd, ".gitignore"), "*\n!.gitignore\n!README.md\n!price.txt\n!new.txt\n");
    writeFileSync(join(h.cwd, "price.txt"), "10\n");
    git(h.cwd, "add", ".");
    git(h.cwd, "commit", "-qm", "Start");
    writeFileSync(join(h.cwd, "price.txt"), "11\n");
    git(h.cwd, "add", "price.txt");
    writeFileSync(join(h.cwd, "price.txt"), "12\n");
    writeFileSync(join(h.cwd, "new.txt"), "new\n");
    const before = git(h.cwd, "status", "--porcelain");

    studio = await secondComputer(root, h);
    await addStudio(h, studio.link);
    const composer = h.page.getByRole("textbox", { name: /message|task/i }).last();
    await composer.fill("Check the shop");
    await composer.press("Enter");
    await expect(h.page.getByText("Checked the shop.").first()).toBeVisible({ timeout: 30_000 });

    const move = async () => {
      const row = h.page.locator("[data-harness-region='sidebar'] .task.is-active");
      await row.getByRole("button", { name: /^Actions: / }).click({ force: true });
      await h.page.getByRole("menuitem", { name: "Continue on another computer" }).click();
      const dialog = h.page.getByRole("dialog", { name: "Continue on another computer" });
      await expect(dialog.getByRole("button", { name: "Move", exact: true })).toBeEnabled();
      return dialog;
    };
    const there = join(root, "studio-home", "Flecten", basename(h.cwd));
    let dialog = await move();
    await expect(dialog.getByText("A new folder will be made there.")).toBeVisible();
    await expect(dialog.getByText(/is not connected on/)).toHaveCount(0);
    await shot("dialog");
    await dialog.getByRole("button", { name: "Move", exact: true }).click();
    await expect.poll(() => existsSync(join(there, "new.txt")), { timeout: 60_000 }).toBe(true);
    await expect.poll(() => git(there, "status", "--porcelain")).toBe(before);
    expect(git(there, "show", ":price.txt")).toBe("11\n");
    expect(readFileSync(join(there, "price.txt"), "utf8")).toBe("12\n");
    // The app follows the chat, and the chat goes on there.
    await expect(h.page.getByRole("button", { name: /^This chat works on studio/ })).toBeVisible();
    await shot("there");
    await composer.fill("Once more");
    await composer.press("Enter");
    await expect(h.page.getByText("Checked the shop.")).toHaveCount(2, { timeout: 30_000 });

    writeFileSync(join(there, "price.txt"), "13\n");
    dialog = await move();
    // The folder it left is found although this repository has no origin.
    await expect(dialog.getByText(`The folder ${basename(h.cwd)} here.`)).toBeVisible();
    await shot("back-dialog");
    await dialog.getByRole("button", { name: "Move", exact: true }).click();
    await expect
      .poll(() => readFileSync(join(h.cwd, "price.txt"), "utf8"), { timeout: 60_000 })
      .toBe("13\n");
    await composer.fill("And here again");
    await composer.press("Enter");
    await expect(h.page.getByText("Checked the shop.")).toHaveCount(3, { timeout: 30_000 });
    expect(git(h.cwd, "worktree", "list").trim().split("\n")).toHaveLength(1);
    await shot("home");
  } finally {
    await studio?.stop();
    await h.close();
    rmSync(root, { recursive: true, force: true });
  }
});

/** A model that writes one file on its first turn and then says it is done. */
async function writingModel(path: string, content: string, reply: string) {
  const server = createHttp(async (request, response) => {
    let text = "";
    for await (const chunk of request) text += chunk;
    const { messages, tools } = JSON.parse(text) as { messages: { role: string }[]; tools?: [] };
    const write = tools?.length && !messages.some(({ role }) => role === "tool");
    const call = { name: "write", arguments: JSON.stringify({ path, content }) };
    const delta = write
      ? { tool_calls: [{ index: 0, id: "call_1", type: "function", function: call }] }
      : { content: reply };
    const choice = { index: 0, delta, finish_reason: write ? "tool_calls" : "stop" };
    response.writeHead(200, { "content-type": "text/event-stream" });
    response.end(
      `data: ${JSON.stringify({ id: "m", object: "chat.completion.chunk", choices: [choice] })}\n\ndata: [DONE]\n\n`,
    );
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("No model address");
  return { url: `http://127.0.0.1:${address.port}/v1`, stop: () => server.close() };
}

test("the agent starts a chat on another computer, hears about it and links to it", async () => {
  const info = test.info();
  test.setTimeout(180_000);
  const root = mkdtempSync(join(tmpdir(), "flecten-e2e-led-"));
  const model = await writingModel("price.txt", "15\n", "Raised the price to 15.");
  const h = await launchApp({
    locale: "en",
    reply: "Studio has the price.",
    firstCalls: [
      {
        name: "chats",
        arguments: {
          operation: "start",
          computer: "studio",
          title: "Raise the price",
          brief: "Set price.txt to 15.",
          model: "e2e/e2e-model",
        },
      },
    ],
  });
  const shot = async (name: string) => {
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.page.setViewportSize({ width, height });
      await hiddenScreenshot(h, info.outputPath(`${name}-${width}.png`));
    }
  };
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=E2E", "-c", "user.email=e2e@example.com", ...args], {
      cwd,
      encoding: "utf8",
    });
  let studio: Awaited<ReturnType<typeof secondComputer>> | undefined;
  try {
    git(h.cwd, "init", "-q", "-b", "main");
    writeFileSync(join(h.cwd, ".gitignore"), "*\n!.gitignore\n!price.txt\n");
    writeFileSync(join(h.cwd, "price.txt"), "10\n");
    git(h.cwd, "add", ".");
    git(h.cwd, "commit", "-qm", "Start");
    writeFileSync(join(h.cwd, "price.txt"), "11\n");

    studio = await secondComputer(root, h, model.url);
    await addStudio(h, studio.link);
    const composer = h.page.getByRole("textbox", { name: /message|task/i }).last();
    await composer.fill("Raise the price on studio");
    await composer.press("Enter");
    const sessions = join(h.cwd, ".flecten", "sessions");
    const news = () =>
      readdirSync(sessions)
        .map((id) => join(sessions, id, "events.jsonl"))
        .filter((path) => existsSync(path))
        .flatMap((path) => readFileSync(path, "utf8").split("\n"))
        .filter((line) => line.includes("Flecten has news from chats you lead")).length;
    await expect.poll(news, { timeout: 40_000 }).toBe(1);
    await h.page.getByRole("button", { name: /1 action/ }).click();
    const row = h.page.locator(".action-item", { hasText: "Raise the price" }).first();
    await expect(row).toContainText("studio");
    await shot("leader");
    expect(readFileSync(join(h.cwd, "price.txt"), "utf8")).toBe("11\n");

    await row.getByRole("button", { name: "Open chat" }).click();
    await expect(h.page.getByText("Raised the price to 15.").first()).toBeVisible({
      timeout: 30_000,
    });
    await expect(h.page.getByRole("button", { name: /^This chat works on studio/ })).toBeVisible();
    await shot("led");
    // Told once, however long the leader stays idle.
    expect(news()).toBe(1);
  } finally {
    await studio?.stop();
    await h.close();
    model.stop();
    rmSync(root, { recursive: true, force: true });
  }
});

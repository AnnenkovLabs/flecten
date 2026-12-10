// Temporary diagnostics for pull request #3: screenshots and a layout audit of the Review tab,
// published as annotations because job logs and artifacts need a session. It never ships.
import { readFile } from "node:fs/promises";
import { chromium, expect, type Page, test } from "@playwright/test";
import { type AppHarness, launchApp, README_MARKER } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const CHUNK = 3800;
const TEXT_PARTS = 3;
const LEVELS = [
  ...Array.from({ length: 10 }, () => "notice"),
  ...Array.from({ length: 10 }, () => "warning"),
  ...Array.from({ length: 8 }, () => "error"),
];
const LADDER: Array<[number, number]> = [
  [1, 0.6],
  [1, 0.45],
  [1, 0.32],
  [0.85, 0.35],
  [0.75, 0.32],
  [0.66, 0.3],
  [0.5, 0.3],
  [0.4, 0.25],
];
let used = 0;

interface Shot {
  name: string;
  png: Buffer;
  weight: number;
}

interface Encoded {
  mime: string;
  data: string;
  note: string;
}

const ANSWER = JSON.stringify({
  areas: [{ title: "Project readme", paths: ["README.md"], reason: "The only document here." }],
  lenses: [{ title: "Wording", instructions: "Flag unclear or misleading sentences." }],
  sessions: [],
  findings: [
    {
      title: "Fixture marker ships in the readme",
      severity: "high",
      confidence: 100,
      file: "README.md",
      startLine: 3,
      evidence: README_MARKER,
      body: "The marker line documents a test fixture instead of the product.",
      suggestion: "Replace the marker with a short project description.",
    },
    {
      title: "Heading names the test harness",
      severity: "medium",
      confidence: 75,
      file: "README.md",
      startLine: 1,
      evidence: "# Flecten E2E",
      body: "Readers expect the product name in the first heading.",
    },
    {
      title: "Readme has no install section",
      severity: "low",
      confidence: 25,
      file: "README.md",
      startLine: 2,
      evidence: "this quote is not in the file",
      body: "A newcomer cannot tell how to run the project.",
    },
  ],
  reviewed: ["README.md"],
  skipped: [],
  decisions: [],
  summary: "Two documentation defects, none of them blocks the change.",
});

function emit(title: string, message: string): boolean {
  const level = LEVELS[used];
  if (!level) return false;
  used += 1;
  const safe = message.split("%").join("%25").split("\r").join("").split("\n").join("%0A");
  process.stdout.write(`\n::${level} title=${title}::${safe}\n`);
  return true;
}

async function setSize(h: AppHarness, width: number, height: number): Promise<void> {
  await h.app.evaluate(
    ({ BrowserWindow }, size: number[]) => {
      const window = BrowserWindow.getAllWindows()[0];
      window?.setMinimumSize(0, 0);
      window?.setContentSize(size[0] ?? 0, size[1] ?? 0);
    },
    [width, height],
  );
  await h.page.setViewportSize({ width, height });
  await expect
    .poll(() => h.page.evaluate(() => [window.innerWidth, window.innerHeight]))
    .toEqual([width, height]);
  await h.page.evaluate(() => document.fonts.ready.then(() => true));
}

async function capture(h: AppHarness, name: string): Promise<Buffer> {
  const path = test.info().outputPath(`${name}.png`);
  await hiddenScreenshot(h, path);
  return readFile(path);
}

async function audit(page: Page): Promise<string> {
  const data = await page.evaluate(() => {
    const box = (selector: string): number[] | null => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return [
        Math.round(rect.x),
        Math.round(rect.y),
        Math.round(rect.width),
        Math.round(rect.height),
        element.scrollHeight - element.clientHeight,
      ];
    };
    const panel = document.querySelector(".review-panel");
    const names = new Set<string>();
    const walk = (rules: CSSRuleList): void => {
      for (const rule of Array.from(rules)) {
        const selector = (rule as CSSStyleRule).selectorText;
        if (typeof selector === "string" && selector.includes(".review-")) {
          for (const match of rule.cssText.matchAll(/var\((--[\w-]+)/g)) names.add(match[1] ?? "");
        }
        const nested = (rule as CSSGroupingRule).cssRules;
        if (nested) walk(nested);
      }
    };
    let sheets = 0;
    for (const sheet of Array.from(document.styleSheets)) {
      try {
        walk(sheet.cssRules);
        sheets += 1;
      } catch {
        // A cross-origin sheet cannot be read.
      }
    }
    const scope = panel ? getComputedStyle(panel) : null;
    const missing = [...names].filter((name) => scope?.getPropertyValue(name).trim() === "");
    const overflow: string[] = [];
    for (const element of Array.from(panel?.querySelectorAll<HTMLElement>("*") ?? [])) {
      if (element.clientWidth === 0 || element.scrollWidth <= element.clientWidth + 1) continue;
      const kind = `${element.tagName.toLowerCase()}.${String(element.className).split(" ")[0]}`;
      overflow.push(`${kind} ${element.scrollWidth}>${element.clientWidth}`);
    }
    return {
      win: [innerWidth, innerHeight],
      docOverflow: document.documentElement.scrollWidth - innerWidth,
      panel: box(".review-panel"),
      head: box(".review-head"),
      setup: box(".review-setup"),
      main: box(".review-main"),
      start: box(".review-start"),
      run: box(".review-run"),
      sheets,
      vars: names.size,
      missing,
      overflow: overflow.slice(0, 10),
      style: scope ? [scope.fontSize, scope.color, scope.backgroundColor, scope.display] : null,
    };
  });
  return JSON.stringify(data);
}

async function toWebp(page: Page, png: Buffer, limit: number): Promise<Encoded> {
  const source = png.toString("base64");
  let data = "";
  let note = "";
  for (const [scale, quality] of LADDER) {
    const url = await page.evaluate(
      async (input: { source: string; scale: number; quality: number }) => {
        const image = new Image();
        image.src = `data:image/png;base64,${input.source}`;
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = Math.round(image.naturalWidth * input.scale);
        canvas.height = Math.round(image.naturalHeight * input.scale);
        const context = canvas.getContext("2d");
        if (!context) throw new Error("2d context is unavailable");
        context.imageSmoothingQuality = "high";
        context.drawImage(image, 0, 0, canvas.width, canvas.height);
        return canvas.toDataURL("image/webp", input.quality);
      },
      { source, scale, quality },
    );
    if (!url.startsWith("data:image/webp")) throw new Error("webp encoding is unavailable");
    data = url.slice(url.indexOf(",") + 1);
    note = `webp ${scale}x q${quality}`;
    if (data.length <= limit) break;
  }
  return { mime: "image/webp", data, note };
}

async function toJpeg(h: AppHarness, png: Buffer, limit: number): Promise<Encoded> {
  let data = "";
  let note = "";
  const steps = [
    [1100, 45],
    [960, 38],
    [840, 32],
    [720, 28],
    [600, 24],
  ] as const;
  for (const [width, quality] of steps) {
    data = await h.app.evaluate(
      ({ nativeImage }, input: { source: string; width: number; quality: number }) => {
        const image = nativeImage.createFromBuffer(Buffer.from(input.source, "base64"));
        const target = Math.min(image.getSize().width, input.width);
        return image
          .resize({ width: target, quality: "best" })
          .toJPEG(input.quality)
          .toString("base64");
      },
      { source: png.toString("base64"), width, quality },
    );
    note = `jpeg ${width}px q${quality}`;
    if (data.length <= limit) break;
  }
  return { mime: "image/jpeg", data, note };
}

async function publish(h: AppHarness, shots: Shot[], notes: string[]): Promise<void> {
  const lines = [...notes];
  let budget = (LEVELS.length - TEXT_PARTS) * CHUNK;
  let weights = shots.reduce((sum, shot) => sum + shot.weight, 0);
  const images: Array<Encoded & { name: string }> = [];
  const browser = await chromium.launch().catch((error: unknown) => {
    lines.push(`chromium: ${String(error).slice(0, 200)}`);
    return undefined;
  });
  const page = browser ? await browser.newPage() : undefined;
  for (const shot of shots) {
    const share = Math.max(CHUNK, Math.floor((budget * shot.weight) / weights / CHUNK) * CHUNK);
    weights -= shot.weight;
    try {
      const image = page
        ? await toWebp(page, shot.png, share).catch(() => toJpeg(h, shot.png, share))
        : await toJpeg(h, shot.png, share);
      const parts = Math.ceil(image.data.length / CHUNK);
      budget -= parts * CHUNK;
      lines.push(`shot ${shot.name}: ${image.note}, ${image.data.length} chars, ${parts} parts`);
      images.push({ ...image, name: shot.name });
    } catch (error) {
      lines.push(`shot ${shot.name} failed: ${String(error).slice(0, 200)}`);
    }
  }
  await browser?.close();
  const text = lines.join("\n");
  const textParts = Math.min(TEXT_PARTS, Math.ceil(text.length / CHUNK));
  for (let index = 0; index < textParts; index += 1) {
    emit(`text|${index + 1}/${textParts}`, text.slice(index * CHUNK, (index + 1) * CHUNK));
  }
  for (const image of images) {
    const total = Math.ceil(image.data.length / CHUNK);
    for (let index = 0; index < total; index += 1) {
      const part = image.data.slice(index * CHUNK, (index + 1) * CHUNK);
      emit(`shot|${image.name}|${image.mime}|${index + 1}/${total}`, part);
    }
  }
}

test.describe.configure({ retries: 0 });

test("probe: screenshots and a layout audit of the Review tab", async () => {
  test.setTimeout(420_000);
  const h = await launchApp({
    reply: ANSWER,
    firstCalls: [],
    locale: "en",
    directory: "flecten-e2e-review-probe",
    user: "e2e",
  });
  const shots: Shot[] = [];
  const notes: string[] = [];
  const step = async (name: string, action: () => Promise<void>): Promise<void> => {
    try {
      await action();
      notes.push(`ok ${name}`);
    } catch (error) {
      const reason = String(error).split("\n").slice(0, 8).join(" / ").slice(0, 600);
      notes.push(`FAIL ${name}: ${reason}`);
    }
  };
  try {
    const { page } = h;
    const panel = page.locator("section.review-panel");
    const paths = panel.getByPlaceholder("src/auth, src/pages/login.tsx");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await step("open", async () => {
      await setSize(h, 1280, 800);
      await page.locator(".side-action--review").click();
      await expect(panel).toBeVisible();
      await page.waitForTimeout(800);
      notes.push(`audit-empty ${await audit(page)}`);
      shots.push({ name: "empty", png: await capture(h, "empty"), weight: 2.5 });
    });
    await step("suggest", async () => {
      await panel.getByRole("button", { name: "Suggest scope", exact: true }).click();
      const area = panel.locator("button.review-choice").filter({ hasText: "Project readme" });
      await expect(area).toBeVisible({ timeout: 60_000 });
      await area.click();
      await panel.locator(".review-suggested-lens").getByRole("button").first().click();
    });
    await step("swarm", async () => {
      await panel
        .locator("button.review-choice")
        .filter({ has: page.getByText("Swarm", { exact: true }) })
        .click();
      if ((await paths.inputValue()) === "") await paths.fill("README.md");
      await panel
        .getByPlaceholder("Focus areas or context for reviewers")
        .fill("Check that the readme describes the product, not the tests.");
      await panel.getByRole("button", { name: "Start review", exact: true }).click();
      await expect(panel.locator(".review-run")).toBeVisible();
      await expect(panel.locator(".review-spinner")).toHaveCount(0, { timeout: 150_000 });
      await page.waitForTimeout(800);
    });
    await step("tall", async () => {
      await setSize(h, 1280, 1500);
      await page.waitForTimeout(400);
      const folded = panel.locator("button.review-fold[aria-expanded='false']");
      for (let guard = 0; guard < 8 && (await folded.count()) > 0; guard += 1) {
        await folded.first().click();
      }
      await page.mouse.move(1, 1);
      await page.waitForTimeout(300);
      notes.push(`audit-run ${await audit(page)}`);
      const text = (await panel.locator(".review-main").innerText()).split("\n").join(" / ");
      notes.push(`run-text ${text.slice(0, 2400)}`);
      shots.push({ name: "tall", png: await capture(h, "tall"), weight: 4.5 });
    });
    await step("narrow", async () => {
      await setSize(h, 860, 760);
      await page.waitForTimeout(400);
      notes.push(`audit-narrow ${await audit(page)}`);
      shots.push({ name: "narrow", png: await capture(h, "narrow"), weight: 2 });
    });
    await step("history", async () => {
      await setSize(h, 1280, 800);
      await panel.getByRole("button", { name: "Review history", exact: true }).click();
      await page.waitForTimeout(500);
      shots.push({ name: "history", png: await capture(h, "history"), weight: 1.5 });
    });
    notes.push(`console ${h.consoleErrors.join(" | ").slice(0, 700)}`);
  } finally {
    await publish(h, shots, notes).catch((error: unknown) => {
      emit("text|1/1", `publish failed: ${String(error).slice(0, 900)}\n${notes.join("\n")}`);
    });
    await h.close();
  }
});

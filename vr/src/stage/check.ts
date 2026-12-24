/**
 * Runs every case of stage-test.html in headless Chrome, several pages at once.
 * Needs `VR_PORT=5191 bunx vite --config vr/vite.config.ts`. Usage: bun vr/src/stage/check.ts <output folder>
 */
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright-core";

const out = process.argv[2] ?? "shots";
const base = "http://localhost:5191/stage-test.html";
const PAGES = 4;
await mkdir(out, { recursive: true });

const browser = await chromium.launch({
  executablePath: "/usr/bin/google-chrome-stable",
  headless: true,
  args: ["--use-angle=gl", "--ignore-gpu-blocklist"],
});
const outside: string[] = [];
const problems: string[] = [];
const open = async (query: string) => {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  // A request that CSP stopped is still reported, as failed with "csp"; anything else left the page.
  const reached = (url: string) => void (url.includes("example.test") && outside.push(url));
  context.on("requestfinished", (request) => reached(request.url()));
  context.on(
    "requestfailed",
    (request) => void (request.failure()?.errorText !== "csp" && reached(request.url())),
  );
  const page = await context.newPage();
  page.on("crash", () => problems.push("page crashed"));
  page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
  await page.goto(`${base}?${query}`);
  return page;
};

const first = await open("");
await first.waitForFunction(() => document.querySelectorAll("#cases button").length > 10);
const ids = await first.evaluate(
  async () =>
    (await import("/src/stage/cases.ts" as string)).CASES.map(
      (c: { id: string }) => c.id,
    ) as string[],
);
await first.close();

const results = (
  await Promise.all(
    Array.from({ length: PAGES }, async (_, n) => {
      const page = await open(`case=${ids.filter((_, i) => i % PAGES === n).join(",")}`);
      await page.waitForFunction(() => window.stageResults, undefined, { timeout: 120_000 });
      return page.evaluate(() => window.stageResults!);
    }),
  )
).flat();
await browser.close();

const lines = results.map((r) => `${r.pass ? "pass" : "FAIL"}  ${r.name}: ${r.detail}`);
lines.push(`network requests to example.test: ${outside.length}`, ...problems);
lines.push(`${results.filter((r) => r.pass).length}/${ids.length} passed`);
await Bun.write(`${out}/stage-check.txt`, `${lines.join("\n")}\n`);
console.log(lines.join("\n"));
process.exit(
  results.every((r) => r.pass) &&
    results.length === ids.length &&
    !outside.length &&
    !problems.length
    ? 0
    : 1,
);

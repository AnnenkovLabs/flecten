import { defineConfig } from "@playwright/test";

// Probe only (pull request #4): job logs need a session, annotations do not. The runner
// process keeps what the list reporter prints and republishes the failure report on exit.
const scope = globalThis as { flectenProbeHook?: boolean };
if (process.env.CI && process.env.TEST_WORKER_INDEX === undefined && !scope.flectenProbeHook) {
  scope.flectenProbeHook = true;
  const original = process.stdout.write.bind(process.stdout) as (...args: unknown[]) => boolean;
  let captured = "";
  process.stdout.write = ((chunk: unknown, ...rest: unknown[]): boolean => {
    const text = typeof chunk === "string" ? chunk : Buffer.from(chunk as Uint8Array).toString();
    if (!text.trimStart().startsWith("::")) captured = (captured + text).slice(-600_000);
    return original(chunk, ...rest);
  }) as typeof process.stdout.write;
  process.on("exit", () => {
    const lines = captured
      .replace(/\u001b\[[0-9;?]*[A-Za-z]/g, "")
      .split("\n")
      .map((line) => line.trimEnd())
      .filter((line) => line.trim().length > 0);
    const totals = lines.filter((line) => /^\s+\d+ (passed|failed|flaky|skipped|did not run)/.test(line));
    if (totals.length === 0) return;
    const start = lines.findIndex((line) => /^\s+1\) /.test(line));
    const failures = start < 0 ? [] : lines.slice(start);
    const review = lines.filter((line) => line.includes("review") && /^\s+[✓✘x-]|ok|fail/.test(line));
    const text = [...totals, "== review ==", ...review.slice(0, 12), "== failures ==", ...failures]
      .join(" \u23ce ")
      .split("%")
      .join("%25");
    for (let index = 0; index < 2; index += 1) {
      const part = text.slice(index * 3800, (index + 1) * 3800);
      if (part) original(`\n::error title=e2e-report-${index + 1}::${part}\n`);
    }
  });
}

export default defineConfig({
  testDir: "./tests/e2e",
  testMatch: "**/*.spec.ts",
  outputDir: ".flecten/e2e-results",
  fullyParallel: false,
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 1 : 0,
  workers: 1,
  timeout: 90_000,
  expect: {
    timeout: 20_000,
    toHaveScreenshot: {
      animations: "disabled",
      caret: "hide",
      scale: "css",
      maxDiffPixelRatio: 0.002,
    },
  },
  reporter: [["list"]],
  use: {
    actionTimeout: 15_000,
    navigationTimeout: 30_000,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
});

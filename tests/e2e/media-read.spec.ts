import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const FFMPEG = "-nostdin -v error -f lavfi -i testsrc=size=320x240:rate=30 -f lavfi -i sine=f=440";
const ENCODE = "-t 4 -pix_fmt yuv420p -c:v mpeg4 -c:a aac";

const MODELS = [
  { hears: true, meta: "Frames · Sound" },
  { hears: false, meta: "Frames · Sound not heard" },
];

for (const { hears, meta } of MODELS)
  test(`an attached video reaches a model that ${hears ? "hears" : "cannot hear"}`, async () => {
    const problem = environmentProblem();
    test.skip(Boolean(problem), problem);
    test.skip(spawnSync("ffmpeg", ["-version"]).status !== 0, "FFmpeg is not installed");
    const part = { startSeconds: 1, endSeconds: 3, framesPerSecond: 1 };
    const h = await launchApp({
      locale: "en",
      reply: "Seen.",
      recordRequests: true,
      firstCalls: [
        { name: "media_read", arguments: { path: "demo.mp4" } },
        { name: "media_read", arguments: { path: "demo.mp4", ...part }, turn: 1 },
      ],
      models: {
        "e2e-model": {
          name: "E2E Mock",
          context: 131072,
          output: 4096,
          tools: true,
          reasoning: false,
          modalities: { input: ["text", "image", ...(hears ? ["audio"] : [])] },
        },
      },
    });
    const { page } = h;
    try {
      const video = join(h.cwd, "demo.mp4");
      const made = spawnSync("ffmpeg", [...`${FFMPEG} ${ENCODE}`.split(" "), video]);
      expect(made.status).toBe(0);
      await page.setViewportSize({ width: 1180, height: 640 });
      const input = await page.context().newCDPSession(page);
      for (const type of ["dragEnter", "drop"] as const)
        await input.send("Input.dispatchDragEvent", {
          type,
          x: 600,
          y: 100,
          data: { items: [], files: [video], dragOperationsMask: 1 },
        });
      const card = page.getByRole("list", { name: "Attachments" }).getByRole("listitem");
      await expect(card).toContainText("Video");
      await hiddenScreenshot(h, test.info().outputPath("attached.png"));
      await page.locator("#prompt").fill("What is in the video?");
      await page.keyboard.press("Enter");
      const calls = page.locator('.action-item:has-text("demo.mp4")');
      await expect(page.getByText("Seen.").first()).toBeVisible();
      await page.getByRole("button", { name: /2 actions/ }).click();
      await expect(calls.last().locator(".action-meta")).toHaveText(meta);
      await hiddenScreenshot(h, test.info().outputPath("read.png"));

      const config = JSON.parse(readFileSync(join(h.cwd, "flecten.config.json"), "utf8"));
      const url = new URL("/control/requests", config.providers.e2e.baseUrl);
      const sent = JSON.stringify(await (await fetch(url)).json());
      expect(sent).toContain("Use media_read with this path");
      expect(sent.split("data:image/jpeg;base64,").length - 1).toBeGreaterThanOrEqual(2);
      expect(sent.includes('"input_audio"')).toBe(hears);
      expect(sent.includes("no audio input and cannot hear it")).toBe(!hears);
      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  });

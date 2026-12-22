import { readFile } from "node:fs/promises";
import { createServer, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const problem = environmentProblem();
test.skip(problem !== undefined, problem);

const picture = join(repoRoot, "docs/assets/twin.png");
const shots = process.env.FLECTEN_VERIFY_SHOTS;

/** Speaks the streaming OpenAI Images API and holds every step until the test releases it. */
async function imageService() {
  const data = (await readFile(picture)).toString("base64");
  const open: ServerResponse[] = [];
  const server: Server = createServer((request, response) => {
    request.resume();
    if (request.method === "GET") {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(JSON.stringify({ data: [{ id: "gpt-image-2.6-sunburst" }] }));
      return;
    }
    response.writeHead(200, { "content-type": "text/event-stream" });
    response.flushHeaders();
    open.push(response);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const send = (type: string) => {
    for (const response of open)
      response.write(`data: ${JSON.stringify({ type, b64_json: data })}\n\n`);
  };
  return {
    url: `http://127.0.0.1:${(server.address() as AddressInfo).port}/v1`,
    calls: () => open.length,
    draft: () => send("image_generation.partial_image"),
    finish() {
      send("image_generation.completed");
      for (const response of open) response.end();
    },
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  };
}

test("a picture is drawn in the thread, keeps its frame and opens after a reload", async () => {
  const service = await imageService();
  const h = await launchApp({
    locale: "ru",
    reply: "Готово, картинка в чате.",
    images: {
      services: { openai: { baseUrl: service.url, headers: { authorization: "Bearer test" } } },
      models: [
        {
          id: "sunburst",
          service: "openai",
          model: "gpt-image-2.6-sunburst",
          useWhen: "Обычные картинки, фото и иллюстрации",
        },
        { id: "flare", service: "openai", model: "gpt-image-2.6-flare", useWhen: "Черновики" },
      ],
    },
    firstCalls: [
      {
        name: "generate_image",
        arguments: { prompt: "Тихая гавань на рассвете", aspectRatio: "16:9", count: 1 },
      },
    ],
  });
  const shot = async (name: string) => {
    if (shots) await hiddenScreenshot(h, join(shots, `${name}.png`));
  };
  try {
    const { page } = h;
    await page.setViewportSize({ width: 1480, height: 940 });
    await page.locator("textarea, [contenteditable=true]").first().fill("Нарисуй гавань");
    await page.keyboard.press("Enter");
    const frame = page.locator(".generated .frame").first();
    await expect(frame.locator("canvas")).toBeVisible();
    await expect.poll(service.calls).toBe(1);
    await page.waitForTimeout(3_500);
    await shot("drawing-1480");
    const before = await frame.boundingBox();
    service.draft();
    await page.waitForTimeout(1_600);
    await shot("draft-1480");
    service.finish();
    await expect(frame.locator("img")).toBeVisible();
    await expect(page.locator(".thread").first()).toContainText("Готово, картинка в чате.");
    await expect(frame.locator("canvas")).toHaveCount(0);
    expect((await frame.boundingBox())?.width).toBeCloseTo(before?.width ?? 0, 0);
    await shot("done-1480");
    await page.setViewportSize({ width: 1180, height: 640 });
    await shot("done-1180");
    await frame.click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await shot("lightbox-1180");
    await page.keyboard.press("Escape");
    await page.reload();
    await page.getByText("Нарисуй гавань", { exact: true }).first().click();
    await expect(frame.locator("img")).toBeVisible();
    await expect(frame.locator("canvas")).toHaveCount(0);
    await page.setViewportSize({ width: 1480, height: 940 });
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await dialog.getByRole("button", { name: "Модели", exact: true }).click();
    const settings = dialog.locator(".image-settings");
    await settings.scrollIntoViewIfNeeded();
    await expect(settings.locator(".model")).toHaveCount(2);
    await shot("settings-1480");
    await settings.locator('[data-model="flare"] [data-move="-1"]').click();
    await expect(settings.locator(".model").first()).toHaveAttribute("data-model", "flare");
    await settings.locator('[data-model="flare"] textarea').fill("Черновики и быстрые варианты");
    await settings.locator("[data-add]").click();
    await expect(settings.locator(".model-composer")).toBeVisible();
    await settings.locator(".model-composer").scrollIntoViewIfNeeded();
    await shot("composer-1480");
    await page.setViewportSize({ width: 1180, height: 640 });
    await settings.locator(".model-composer .actions").scrollIntoViewIfNeeded();
    await shot("composer-1180");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
    service.close();
  }
});

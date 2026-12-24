/**
 * Stills of a round played by the synthetic person, joined into one sheet.
 *   bun vr/scripts/round-shots.ts out.jpg "round=toss&player=arm" 9 12 15.2
 */
import { chromium } from "playwright-core";

const [out = "round.jpg", query = "", ...times] = process.argv.slice(2);
const browser = await chromium.launch({
  executablePath: "/usr/bin/google-chrome-stable",
  args: ["--use-angle=gl-egl", "--ignore-gpu-blocklist", "--enable-gpu"],
});
const page = await browser.newPage({ viewport: { width: 900, height: 700 } });
page.on("pageerror", (error) => console.log("page:", error.message));
await page.goto(`http://localhost:${process.env.PORT ?? 5190}/games-test.html?manual&${query}`);
await page.waitForSelector("#bar[data-ready]", { state: "attached", timeout: 60000 });
const images: string[] = [];
let now = 0;
for (const time of times.map(Number)) {
  images.push(
    await page.evaluate((seconds) => {
      const { test } = window as unknown as {
        test: { advance(seconds: number): void; shot(): string };
      };
      test.advance(seconds);
      return test.shot();
    }, time - now),
  );
  now = time;
}
console.log(
  JSON.stringify(
    await page.evaluate(() => {
      const { test } = window as unknown as { test: { state(): unknown; stats(): unknown } };
      return [test.state(), test.stats()];
    }),
  ),
);
const columns = Math.min(3, images.length);
const sheet = await browser.newPage({
  viewport: { width: columns * 600, height: Math.ceil(images.length / columns) * 467 },
});
await sheet.setContent(
  `<body style="margin:0;display:grid;grid-template-columns:repeat(${columns},600px)">${images.map((src) => `<img width="600" src="${src}">`).join("")}</body>`,
);
await sheet.screenshot({ path: out, type: "jpeg", quality: 88 });
await browser.close();

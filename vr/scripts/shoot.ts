/**
 * Screenshots of room-test.html into shots/.
 *   bun vr/scripts/shoot.ts seated "close=view=close&mood=working" "hop=view=close&gesture=hop@8x120"
 * `@NxMS` takes N frames MS apart and joins them into one contact sheet. PORT defaults to 5192.
 */
import { chromium } from "playwright-core";

interface Test { ready: Promise<void>; info(): unknown }

const base = `http://localhost:${process.env.PORT ?? 5192}/room-test.html`;
const shots = new URL("../shots/", import.meta.url).pathname;
const browser = await chromium.launch({
  executablePath: "/usr/bin/google-chrome-stable",
  args: ["--use-angle=gl-egl", "--ignore-gpu-blocklist", "--enable-gpu"],
});

for (const spec of process.argv.slice(2)) {
  const [body = "", frames] = spec.split("@");
  const cut = body.indexOf("=");
  const name = cut < 0 ? body : body.slice(0, cut);
  const query = cut < 0 ? "" : body.slice(cut + 1);
  const [count, every] = (frames ?? "1x0").split("x").map(Number) as [number, number];
  const size = count > 1 ? { width: 480, height: 360 } : { width: 1440, height: 960 };
  const page = await browser.newPage({ viewport: size });
  const problems: string[] = [];
  page.on("console", (m) => (m.type() === "error" || m.type() === "warning") && problems.push(m.text()));
  page.on("pageerror", (e) => problems.push(e.message));
  await page.goto(`${base}?${query}`);
  await page.mouse.move(size.width / 2, size.height / 2);
  await page.waitForFunction(() => (window as unknown as { test?: unknown }).test);
  await page.evaluate(() => (window as unknown as { test: Test }).test.ready);
  if (count === 1) {
    await page.waitForTimeout(Number(new URLSearchParams(query).get("wait") ?? 2200));
    await page.screenshot({ path: `${shots}${name}.png` });
  } else {
    await page.waitForTimeout(Number(new URLSearchParams(query).get("wait") ?? 0));
    const images: string[] = [];
    for (let i = 0; i < count; i++) {
      images.push((await page.screenshot({ type: "jpeg", quality: 90 })).toString("base64"));
      await page.waitForTimeout(every);
    }
    const columns = Math.min(3, count);
    const sheet = await browser.newPage({ viewport: { width: columns * size.width, height: Math.ceil(count / columns) * size.height } });
    await sheet.setContent(`<body style="margin:0;display:grid;grid-template-columns:repeat(${columns},${size.width}px)">${images.map((data) => `<img src="data:image/jpeg;base64,${data}">`).join("")}</body>`);
    await sheet.screenshot({ path: `${shots}${name}.png` });
    await sheet.close();
  }
  const info = await page.evaluate(() => (window as unknown as { test: Test }).test.info());
  console.log(name, JSON.stringify(info), problems.slice(0, 4).join(" | ").slice(0, 1500));
  await page.close();
}
await browser.close();

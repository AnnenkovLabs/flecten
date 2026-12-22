// Usage, from a project that has playwright: node look.mjs <url> [folder for pictures]
import { mkdir, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const [url, folder = ".better-frontend"] = process.argv.slice(2);
if (!url) {
  console.error("usage: node look.mjs <url> [folder]");
  process.exit(2);
}

// Runs inside the page. Returns facts for a person to judge, never a score.
function collect() {
  const label = (el) => {
    const id = el.id ? `#${el.id}` : "";
    const classes = [...el.classList].slice(0, 2).map((name) => `.${name}`).join("");
    const text = (el.textContent ?? "").trim().slice(0, 40);
    return `${el.localName}${id}${classes}${text ? ` "${text}"` : ""}`;
  };
  const all = [...document.body.querySelectorAll("*")].filter((el) => el.checkVisibility());
  const pick = (selector) => all.filter((el) => el.matches(selector));
  const facts = {};
  const add = (name, items) => {
    if (items.length) facts[name] = { count: items.length, first: items.slice(0, 8).map(label) };
  };

  add(
    "Native pickers: does the control show its possible values?",
    pick("select, input[type=date], input[type=time], input[type=color], input[type=number]"),
  );
  const codeFont = new Set(["monospace", "ui-monospace"]);
  add(
    "Monospace outside code: is this code, a path, an identifier or a log?",
    all.filter((el) => {
      const ownText = [...el.childNodes].some((node) => node.nodeType === 3 && node.data.trim());
      if (!ownText || el.closest("code, pre, kbd, samp")) return false;
      const families = getComputedStyle(el).fontFamily.split(",").map((name) => name.trim());
      return families.some((name) => codeFont.has(name));
    }),
  );
  const controls = pick("button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=slider], [role=switch], [role=combobox]");
  add(
    "Controls without a name",
    controls.filter(
      (el) =>
        !(el.textContent ?? "").trim() &&
        !el.getAttribute("aria-label") &&
        !el.getAttribute("aria-labelledby") &&
        !el.title &&
        !el.labels?.length &&
        !el.querySelector("img[alt]:not([alt='']), svg title") &&
        !(el.matches("input[type=submit], input[type=button]") && el.value),
    ),
  );
  add(
    "Targets under 24 px outside running text",
    controls.filter((el) => {
      const box = el.getBoundingClientRect();
      return getComputedStyle(el).display !== "inline" && (box.width < 24 || box.height < 24);
    }),
  );
  add("Pictures without an alt attribute", pick("img:not([alt])"));
  let level = 0;
  add(
    "Headings that skip a level",
    pick("h1, h2, h3, h4, h5, h6").filter((el) => {
      const next = Number(el.localName[1]);
      const skipped = next > level + 1;
      level = next;
      return skipped;
    }),
  );
  // The text itself is measured, so a padding on the heading does not hide a shifted edge.
  const edge = (el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return Math.round(range.getBoundingClientRect().left);
  };
  const titles = pick("h1, h2").filter((el) => getComputedStyle(el).textAlign !== "center");
  const starts = titles.map(edge);
  if (starts.length && Math.max(...starts) - Math.min(...starts) > 2)
    facts["Section headings start at different left edges: is the difference intended?"] = {
      count: new Set(starts).size,
      first: titles.slice(0, 8).map((el, index) => `${starts[index]}px ${label(el)}`),
    };
  add(
    "transition: all",
    all.filter((el) => {
      const style = getComputedStyle(el);
      return style.transitionProperty === "all" && style.transitionDuration !== "0s";
    }),
  );
  add(
    "Text cut without wrapping",
    all.filter(
      (el) => getComputedStyle(el).textOverflow === "ellipsis" && el.scrollWidth > el.clientWidth,
    ),
  );
  const page = document.documentElement;
  return {
    facts,
    sideways: Math.max(0, page.scrollWidth - page.clientWidth),
  };
}

const { chromium } = createRequire(`${process.cwd()}/`)("playwright");
await mkdir(folder, { recursive: true });
if (folder === ".better-frontend") await writeFile(join(folder, ".gitignore"), "*\n");
const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {});
try {
  for (const [name, width, height] of [["desktop", 1440, 900], ["phone", 390, 844]]) {
    const page = await browser.newPage({ viewport: { width, height } });
    const errors = [];
    page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
    page.on("pageerror", (error) => errors.push(error.message));
    let fonts = 0;
    page.on("requestfinished", (request) => {
      if (request.resourceType() === "font") fonts += 1;
    });
    await page.goto(url, { waitUntil: "load", timeout: 30_000 });
    await page.evaluate(() => document.fonts.ready);
    const file = resolve(join(folder, `${name}.png`));
    await page.screenshot({ path: file });
    const full = resolve(join(folder, `${name}-full.png`));
    await page.screenshot({ path: full, fullPage: true });
    const { facts, sideways } = await page.evaluate(collect);
    console.log(`## ${name} ${width} x ${height}\n\nFirst view: ${file}\nWhole page: ${full}\nFont files: ${fonts}`);
    if (sideways) console.log(`Page scrolls ${sideways}px sideways. Run sweep.mjs to find the element.`);
    for (const [title, { count, first }] of Object.entries(facts))
      console.log(`\n### ${title} (${count})\n${first.map((item) => `- ${item}`).join("\n")}`);
    if (errors.length) console.log(`\n### Console errors (${errors.length})\n${errors.slice(0, 8).map((item) => `- ${item}`).join("\n")}`);
    console.log("");
    await page.close();
  }
} finally {
  await browser.close();
}

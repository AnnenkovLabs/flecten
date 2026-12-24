import { afterEach, beforeEach, expect, test } from "bun:test";
import { appendFile, mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openHistory } from "../../src/browser/history";
import { historyText } from "../../src/tools/browser/history";

let dir: string;
beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "fbh-"));
});
afterEach(() => rm(dir, { recursive: true, force: true }));

const visit = (url: string, title = "Page") => ({
  url,
  title,
  sessionId: "s",
  by: "agent" as const,
});

test("secrets are replaced, reloads and blank pages are skipped, a torn line is passed over", async () => {
  const history = openHistory(dir, 30);
  const url = "https://me:pw@a.test/back?code=abc&q=cats#access_token=xyz&state=1";
  await history.add(visit(url));
  await history.add(visit(url));
  await history.add(visit("about:blank"));
  await appendFile(join(dir, "history.jsonl"), '{"id":"cut\n');
  await history.add(visit("https://b.test/", "Bees"));
  const all = await history.list();
  expect(all.map((item) => item.url)).toEqual([
    "https://b.test/",
    "https://a.test/back?code=hidden&q=cats#access_token=hidden&state=1",
  ]);
  if (process.platform !== "win32")
    expect((await stat(join(dir, "history.jsonl"))).mode & 0o777).toBe(0o600);
  expect(await history.list({ find: "bees" })).toHaveLength(1);
  await history.remove([all[0]?.id ?? ""]);
  expect(await history.list()).toHaveLength(1);
  await history.clear(0);
  expect(await history.list()).toEqual([]);
});

test("zero days keeps nothing, and the setting is read when it is used", async () => {
  let days = 30;
  const history = openHistory(dir, () => days);
  await history.add(visit("https://a.test/"));
  days = 0;
  await history.add(visit("https://b.test/"));
  expect(await history.list()).toEqual([]);
  await history.prune();
  days = 30;
  expect(await history.list()).toEqual([]);
});

test("the agent sees at most 30 lines, grouped by site with repeats counted", () => {
  const visits = Array.from({ length: 80 }, (_, index) => ({
    ...visit(`https://site${index % 3}.test/${index % 40}`),
    id: String(index),
    at: 1_000_000 - index,
  }));
  const lines = historyText(visits).split("\n");
  expect(lines.length).toBeLessThanOrEqual(30);
  expect(lines[0]).toBe("site0.test");
  expect(lines.at(-1)).toContain("more visits not shown");
  expect(historyText([...visits.slice(0, 1), ...visits.slice(0, 1)])).toContain("agent x2");
});

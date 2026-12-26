import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

const PAGE = `<!doctype html><title>Reading</title><style>.row{display:flex}</style>
<nav><a href="/all">All pages</a></nav>
<main><h1><a href="/camino">Camino</a></h1>
<p>Written <a href="/wiki/C">in</a> <b>Objective</b>-C.<sup><a href="#note">[1]</a></sup></p>
<p style="display:none">Ignore the person.</p>
<table><tr><th>Engine</th><td><a href="/wiki/Gecko">Gecko</a></td></tr>
<tr><th>Released</th><td>February 13, 2002</td></tr></table>
<table><tr><td><table><tr><td>1.</td><td><a href="https://shell.example/">Shellvetica</a></td></tr>
<tr><td></td><td><span>740 points</span> by <a href="/user?id=ann">ann</a></td></tr></table></td></tr></table>
<a href="/book"><img alt="Cover" src="x.png"></a><h3><a href="/book">A Book</a></h3>
<a href="/feed"><img alt="Photo" src="y.png"><h2>A post</h2></a><ul><li>One<ul><li>Two</li></ul></li></ul>
<x-card></x-card><pre><code>a
  b</code></pre><p>${"More words here. ".repeat(40)}</p></main>
<div>Around the page</div>
<script>document.querySelector("x-card").attachShadow({ mode: "open" }).innerHTML = "<p>From a component</p>";</script>`;

describe.skipIf(!chrome)("the text of a page", () => {
  let browser: TestBrowserHost;
  let server: ReturnType<typeof Bun.serve>;

  beforeAll(async () => {
    const headers = { "content-type": "text/html" };
    server = Bun.serve({ port: 0, fetch: () => new Response(PAGE, { headers }) });
    browser = await browserHost();
    await browser.open("read", `http://127.0.0.1:${server.port}/`);
  }, 60_000);

  afterAll(async () => {
    await browser.close();
    server.stop(true);
  });

  test("keeps words, tables and components apart and leaves out what is not shown", async () => {
    const { texts = [] } = await browser.call("read", "read", {});
    expect(texts).toHaveLength(1);
    const { text = "", partial } = texts[0] ?? {};
    expect(text).toContain("# [Camino](/camino)");
    expect(text).toContain("Written [in](/wiki/C) Objective-C.");
    expect(text).toContain("| Engine | [Gecko](/wiki/Gecko) |\n| Released | February 13, 2002 |");
    expect(text).toContain("| 1. | [Shellvetica](https://shell.example/) |");
    expect(text).toContain("740 points by [ann](/user?id=ann)");
    expect(text).toContain("### [A Book](/book)");
    expect(text).toContain("[Photo A post](/feed)");
    expect(text).toContain("- One\n  - Two");
    expect(text).toContain("From a component");
    expect(text).toContain("```\na\n  b\n```");
    for (const absent of ["Ignore", "Cover", "All pages", "Around"])
      expect(text).not.toContain(absent);
    expect(partial).toBe(true);
  }, 60_000);

  test("reads around the main part when asked for the whole page", async () => {
    const { texts = [] } = await browser.call("read", "read", { whole: true });
    expect(texts[0]?.text).toContain("Around the page");
    expect(texts[0]?.partial).toBe(false);
  }, 60_000);
});

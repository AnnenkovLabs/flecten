import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { MERMAID_CONFIG } from "../../ui/src/lib/markdown/mermaid";
import {
  renderMarkdown,
  renderMarkdownBlocks,
  splitCodeBlock,
} from "../../ui/src/lib/markdown/render";
import {
  parseSummaryMessage,
  SANITIZE_CONFIG,
  SUMMARY_CSP,
  SUMMARY_SANDBOX,
  sanitizeHtml,
  sanitizeSvg,
} from "../../ui/src/lib/markdown/sanitize";
import { ACCENT_ROLES_CSS, summaryKitCss } from "../../ui/src/lib/markdown/summary-kit";
import { themeCss } from "../../ui/src/lib/markdown/theme";
import { HARNESS_TOKENS } from "../../ui/src/lib/markdown/tokens";

describe("answer syntax", () => {
  it("strikes text out only between two tildes", () => {
    expect(renderMarkdown("10~20 to 30~40 min")).not.toContain("<del>");
    expect(renderMarkdown("~~old~~")).toContain("<del>old</del>");
  });

  it("leaves formulas as they are written", () => {
    expect(renderMarkdown("So \\(a_1 + b_2 * c * d\\) holds")).toContain("\\(a_1 + b_2 * c * d\\)");
    const display = renderMarkdown("Then:\n\\[\nx_1\n= y_2\n\\]");
    expect(display).toContain('class="language-latex"');
    expect(display).toContain("= y_2\n\\]");
  });

  it("ends a bare address at a full-width mark", () => {
    expect(renderMarkdown("https://example.com\uff0cthen")).toContain('href="https://example.com"');
  });

  it("closes bold between a full-width bracket and a Japanese letter", () => {
    expect(renderMarkdown("この**重要（です）**ね")).toContain("<strong>重要（です）</strong>");
  });

  it("breaks a line in a table cell and escapes every other tag", () => {
    const html = renderMarkdown("| a |\n| --- |\n| x<br>y<i>z</i> |");
    expect(html).toContain("x<br>y&lt;i&gt;");
  });

  it("shows footnotes literally", () => {
    const html = renderMarkdown("Text[^1]\n\n[^1]: note");
    expect(html).not.toContain("<a ");
    expect(html).toContain("<p>[^1]: note</p>");
  });

  it("shows an address it does not open", () => {
    expect(renderMarkdown("[open](vscode://file/tmp/a)")).toContain(
      "open (<code>vscode://file/tmp/a</code>)",
    );
  });

  it("serves a project picture and links a remote one", () => {
    expect(renderMarkdown("![chart](out/my%20chart.png)")).toContain(
      'src="flecten-media://workspace?path=out%2Fmy+chart.png&amp;v=0"',
    );
    const remote = renderMarkdown("[![badge](https://example.com/b.png)](https://example.com)");
    expect(remote).not.toContain("<img");
    expect(remote.match(/<a /g)?.length).toBe(1);
  });

  it("splits a code block so that its header can stay while the code grows", () => {
    const [short, long] = ["```ts\na\n```", "```ts\na\nb\n```"].map((source) =>
      splitCodeBlock(renderMarkdownBlocks(source)[0] ?? ""),
    );
    expect(short?.head).toBe(long?.head);
    expect(long?.body).toStartWith("<pre><code");
  });

  it("shows text that the parser cannot take as it is", () => {
    const deep = ">".repeat(20_000);
    expect(renderMarkdownBlocks(deep)).toHaveLength(1);
    expect(renderMarkdown(deep)).toContain("&gt;");
  });
});

describe("renderMarkdown", () => {
  it("renders link and image hints through the shared custom tooltip", () => {
    const html = renderMarkdown(
      '[Docs](https://example.com "Read docs")\n\n![Preview](https://example.com/a.png "Image details")',
    );
    // The real address stands before what the title claims.
    expect(html).toContain('data-tooltip="https://example.com (Read docs)"');
    expect(renderMarkdown('![Preview](chart.png "Image details")')).toContain(
      'data-tooltip="Image details"',
    );
    expect(html).not.toContain(" title=");
    expect(sanitizeHtml('<span title="Full value">Short</span>')).toContain(
      'data-tooltip="Full value"',
    );
  });
  it("renders headings and paragraphs", () => {
    const html = renderMarkdown("# Title\n\nBody");
    expect(html).toContain("<h1>Title</h1>");
    expect(html).toContain("<p>Body</p>");
  });

  it("renders GFM tables", () => {
    const html = renderMarkdown("| Name | Value |\n| --- | --- |\n| one | 1 |");
    expect(html).toContain("<table>");
    expect(html).toContain("<th>Name</th>");
    expect(html).toContain("<td>one</td>");
  });

  it("renders fenced code with a language", () => {
    const html = renderMarkdown('```ts\nconst x = "<img>";\n```');
    expect(html).toContain('class="language-ts"');
    expect(html).toContain("&lt;img&gt;");
  });

  it("labels every fence and gives it a copy button with an accessible name", () => {
    const html = renderMarkdown("```ts\nconst x = 1;\n```\n\n```\nplain\n```");
    expect(html.match(/class="code-copy"/g)?.length).toBe(2);
    expect(html).toContain('<span class="code-lang">ts</span>');
    expect(html).toContain('<span class="code-lang">text</span>');
    expect(html).toContain('type="button"');
    expect(html).toContain('aria-label="Копировать код: ts"');
    expect(html).toContain('aria-label="Копировать код"');
    expect(html).toContain(">Копировать</button>");
  });

  it("renders mermaid fences as a diagram with a source alternative", () => {
    const html = renderMarkdown("```mermaid\ngraph TD\n  A --> B\n```");
    expect(html).toContain("mermaid-diagram");
    expect(html).toContain("mermaid-canvas");
    expect(html).toContain('class="language-mermaid"');
    expect(html).toContain("<summary>Исходный код диаграммы</summary>");
    expect(html).toContain("A --&gt; B");
    expect(html).toContain('aria-label="Копировать код: mermaid"');
  });

  it("rejects an empty mermaid SVG", () => {
    expect(sanitizeSvg("<svg></svg>")).toBeNull();
  });

  it("draws diagram labels as SVG text, because the sanitizer drops foreignObject", () => {
    expect(MERMAID_CONFIG.htmlLabels).toBe(false);
    expect(MERMAID_CONFIG.securityLevel).toBe("strict");
  });

  it("renders task lists", () => {
    const html = renderMarkdown("- [x] done\n- [ ] todo");
    expect(html).toContain('<input checked="" disabled="" type="checkbox">');
    expect(html).toContain("done");
  });

  it("opens links in a new tab without a referrer", () => {
    const html = renderMarkdown("[site](https://example.com)");
    expect(html).toContain('href="https://example.com"');
    expect(html).toContain('rel="noreferrer noopener"');
    expect(html).toContain('target="_blank"');
  });

  it("preserves local file citations with line ranges while still blocking unsafe schemes", () => {
    const html = renderMarkdown(
      "[readme](README.md:50-55) [nested](yandex/README.md:9,17) [bad](javascript:123)",
    );
    expect(html).toContain('href="README.md:50-55"');
    expect(html).toContain('href="yandex/README.md:9,17"');
    expect(html).not.toContain("javascript:123");
  });

  it("does not turn raw HTML into live markup", () => {
    const html = renderMarkdown('<img src=x onerror="alert(1)">');
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img");
  });
});

describe("sanitizeHtml", () => {
  it("removes scripts and their content", () => {
    const html = sanitizeHtml("<p>ok</p><script>alert(1)</script>");
    expect(html).toContain("<p>ok</p>");
    expect(html).not.toContain("<script");
    expect(html).not.toContain("alert");
  });

  it("removes event handlers from images", () => {
    const html = sanitizeHtml('<img src="x" onerror="alert(1)">');
    expect(html).toContain('<img src="x">');
    expect(html.toLowerCase()).not.toContain("onerror");
  });

  it("removes javascript URLs", () => {
    const html = sanitizeHtml('<a href="javascript:alert(1)">x</a>');
    expect(html).not.toContain("javascript:");
    expect(html).toContain("<a>x</a>");
  });

  it("removes javascript URLs hidden behind whitespace", () => {
    const html = sanitizeHtml('<a href="java\nscript:alert(1)">x</a>');
    expect(html).not.toContain("href");
    expect(html).not.toContain("javascript:");
  });

  it("removes javascript URLs hidden behind entities", () => {
    const letter = sanitizeHtml('<a href="jav&#x61;script:alert(1)">x</a>');
    const colon = sanitizeHtml('<a href="javascript&#58;alert(1)">x</a>');
    expect(letter).not.toContain("href");
    expect(colon).not.toContain("href");
  });

  it("keeps query separators in links", () => {
    const html = renderMarkdown("[x](https://example.com/?a=1&b=2)");
    expect(html).toContain('href="https://example.com/?a=1&amp;b=2"');
    expect(html).not.toContain("&amp;amp;");
  });

  it("removes iframes, objects, embeds and external styles", () => {
    const html = sanitizeHtml(
      '<p>ok</p><iframe src="https://example.com"></iframe><object></object><embed><style>body{color:red}</style>',
    );
    expect(html).toContain("<p>ok</p>");
    expect(html).not.toContain("<iframe");
    expect(html).not.toContain("<object");
    expect(html).not.toContain("<embed");
    expect(html).not.toContain("<style");
  });

  it("drops inline styles", () => {
    const html = sanitizeHtml('<p style="color:red">x</p>');
    expect(html).toBe("<p>x</p>");
  });

  it("keeps copy buttons with an accessible name and no handlers", () => {
    const html = sanitizeHtml(
      '<button type="button" class="code-copy" aria-label="Копировать" onclick="alert(1)">x</button>',
    );
    expect(html).toContain("<button");
    expect(html).toContain('type="button"');
    expect(html).toContain('class="code-copy"');
    expect(html).toContain('aria-label="Копировать"');
    expect(html).not.toContain("onclick");
  });

  it("keeps the allowlist free of active content", () => {
    expect(SANITIZE_CONFIG.ALLOWED_TAGS).not.toContain("script");
    expect(SANITIZE_CONFIG.ALLOWED_TAGS).not.toContain("iframe");
    expect(SANITIZE_CONFIG.ALLOWED_ATTR).not.toContain("style");
    expect(SANITIZE_CONFIG.ALLOWED_ATTR).not.toContain("onerror");
    expect(SANITIZE_CONFIG.ALLOW_DATA_ATTR).toBe(false);
  });
});

describe("summary messages", () => {
  it("accepts a bounded height message", () => {
    expect(
      parseSummaryMessage({ type: "flecten-summary", version: 1, kind: "height", height: 480.4 }),
    ).toEqual({ type: "flecten-summary", version: 1, kind: "height", height: 481 });
  });

  it("rejects invalid height messages", () => {
    const base = { type: "flecten-summary", version: 1, kind: "height" };
    expect(parseSummaryMessage({ ...base, height: -1 })).toBeNull();
    expect(parseSummaryMessage({ ...base, height: Number.NaN })).toBeNull();
    expect(parseSummaryMessage({ ...base, height: "480" })).toBeNull();
    expect(parseSummaryMessage({ ...base, height: 20001 })).toBeNull();
    expect(parseSummaryMessage({ ...base, version: 2, height: 480 })).toBeNull();
    expect(
      parseSummaryMessage({ type: "other", version: 1, kind: "height", height: 480 }),
    ).toBeNull();
  });

  it("accepts only known actions with a bounded payload", () => {
    const message = {
      type: "flecten-summary",
      version: 1,
      kind: "action",
      action: "copy",
      payload: "text",
    } as const;
    expect(parseSummaryMessage(message)).toEqual(message);
    expect(parseSummaryMessage({ ...message, action: "eval" })).toBeNull();
    expect(parseSummaryMessage({ ...message, payload: "" })).toBeNull();
    expect(parseSummaryMessage({ ...message, payload: "x".repeat(4001) })).toBeNull();
  });

  it("accepts ready and content notifications from the frame", () => {
    const base = { type: "flecten-summary", version: 1 } as const;
    expect(parseSummaryMessage({ ...base, kind: "ready" })).toEqual({ ...base, kind: "ready" });
    expect(parseSummaryMessage({ ...base, kind: "content" })).toEqual({
      ...base,
      kind: "content",
    });
    expect(parseSummaryMessage({ ...base, kind: "ready", extra: true })).toEqual({
      ...base,
      kind: "ready",
    });
    expect(parseSummaryMessage({ ...base, version: 2, kind: "ready" })).toBeNull();
  });

  it("pins the iframe sandbox and content policy", async () => {
    const source = readFileSync(
      new URL("../../ui/src/components/HtmlSummary.svelte", import.meta.url),
      "utf8",
    );
    expect(SUMMARY_SANDBOX).toBe("allow-scripts");
    expect(source).toContain("sandbox={SUMMARY_SANDBOX}");
    expect(source).not.toContain("allow-same-origin");
    expect(SUMMARY_CSP).toContain("default-src 'none'");
    expect(SUMMARY_CSP).toContain("script-src 'unsafe-inline'");
    expect(SUMMARY_CSP).toContain("connect-src 'none'");
    expect(SUMMARY_CSP).toContain("img-src data: blob:");
    expect(SUMMARY_CSP).not.toContain("img-src data: blob: https:");
    const summaryProtocol = new URL("../../shell/summary-protocol.mjs", import.meta.url);
    expect(await Bun.file(summaryProtocol).text()).toContain(SUMMARY_CSP);
    const shell = await Bun.file(new URL("../../shell/main.mjs", import.meta.url)).text();
    expect(shell).toContain('protocol.handle("flecten-summary"');
  });
});

describe("theme", () => {
  it("ships the Wikipedia layout classes", () => {
    for (const className of [
      ".float-right",
      ".float-left",
      ".infobox",
      ".thumb",
      ".gallery",
      ".toc",
      ".diagram",
    ]) {
      expect(themeCss).toContain(className);
    }
  });

  it("ships the summary layout kit", () => {
    for (const className of [
      ".lead",
      ".stat-grid",
      ".stat-value",
      ".stat-label",
      ".card",
      ".split",
      ".callout",
      ".is-good",
      ".is-warn",
      ".is-bad",
      ".pill-row",
      ".pill",
      ".meta",
    ]) {
      expect(themeCss).toContain(className);
    }
    expect(themeCss).toContain(".markdown.summary");
  });

  it("uses harness tokens and fluid measure", () => {
    expect(themeCss).toContain("Manrope");
    expect(themeCss).toContain("--primary");
    expect(themeCss).toContain("max-width: none");
    expect(themeCss).toContain("overflow-x: auto");
    expect(themeCss).toContain("@media (max-width: 640px)");
    expect(themeCss).toContain("box-sizing: border-box");
  });

  it("matches the token values declared in app.css", () => {
    const appCss = readFileSync(new URL("../../ui/src/app.css", import.meta.url), "utf8");
    const start = appCss.indexOf(":root {");
    const root = appCss.slice(start, appCss.indexOf("}", start));
    for (const [name, value] of Object.entries(HARNESS_TOKENS)) {
      const match = root.match(new RegExp(`${name}:\\s*([^;]+);`));
      expect(match?.[1]?.trim()).toBe(value);
    }
  });

  it("keeps accent inside focus and active tab roles", () => {
    const blocks = themeCss.match(/[^{}]+\{[^{}]*var\(--primary\)[^{}]*\}/g) ?? [];
    expect(blocks.length).toBeGreaterThan(0);
    for (const block of blocks) {
      expect(block).toMatch(
        /focus-visible|aria-selected="true"|::highlight\(flecten-find-current\)/,
      );
    }
    expect(themeCss).not.toContain("var(--primary-hover)");
    expect(themeCss).not.toContain("accent-color: var(--primary)");
  });

  it("ships the interactive and diagram kit of the summary", () => {
    for (const className of [
      "table[data-sort]",
      "input[data-filter]",
      ".bars",
      ".bar-track",
      ".flow",
      ".timeline",
      ".thumb.is-left",
      "[data-toggle]",
      "button.is-primary",
    ]) {
      expect(summaryKitCss).toContain(className);
    }
  });

  it("gives accent to the summary only through its roles", () => {
    const blocks = summaryKitCss.match(/[^{}]+\{[^{}]*var\(--primary\)[^{}]*\}/g) ?? [];
    for (const block of blocks) expect(block).toMatch(/focus-visible|is-primary/);
    for (const role of [":focus-visible", '[aria-selected="true"]', ".is-primary"]) {
      expect(ACCENT_ROLES_CSS).toContain(role);
    }
    expect(ACCENT_ROLES_CSS).toContain("--primary:var(--summary-accent)");
    for (const token of ["--success", "--error", "--on-primary", "--primary-end", "--ease"]) {
      expect(Object.keys(HARNESS_TOKENS)).toContain(token);
    }
  });

  it("uses one typeface and no embedded second font", () => {
    expect(themeCss).toContain("Manrope");
    expect(themeCss).not.toContain("@font-face");
    const families = themeCss.match(/font-family:[^;]+;/g) ?? [];
    for (const declaration of families) {
      expect(declaration).toMatch(/var\(--(?:font|mono)/);
    }
  });

  it("draws mermaid by hand in the Excalidraw font and lets its colours follow the theme", () => {
    expect(MERMAID_CONFIG.handDrawn).toBe(true);
    expect(MERMAID_CONFIG.fontFamily).toStartWith('"Excalifont"');
    expect(MERMAID_CONFIG.themeVariables.primaryColor).toStartWith("light-dark(");
  });

  it("lets the summary iframe load the embedded Manrope faces", () => {
    expect(SUMMARY_CSP).toContain("font-src data:");
    expect(HARNESS_TOKENS["--font"]).toContain("Manrope");
  });

  it("splits markdown into sanitized blocks while preserving reference links", () => {
    const blocks = renderMarkdownBlocks(
      "# Title\n\nRead [the guide][docs].\n\n```ts\nconst ok = true;\n```\n\n[docs]: https://example.com/guide",
    );
    expect(blocks).toHaveLength(3);
    expect(blocks[0]).toContain("<h1>Title</h1>");
    expect(blocks[1]).toContain('href="https://example.com/guide"');
    expect(blocks[2]).toContain('class="language-ts"');
    expect(renderMarkdownBlocks("")).toEqual([]);
  });
});

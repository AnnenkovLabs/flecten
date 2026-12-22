import { describe, expect, it } from "bun:test";
import { join } from "node:path";
import { Node } from "@tiptap/pm/model";
import { promptSchema } from "../../ui/src/lib/composer/prompt-document";
import { readHtml } from "../../ui/src/lib/composer/prompt-html";
import { promptMarkdown } from "../../ui/src/lib/composer/prompt-markdown";

async function paste(name: string): Promise<string | null> {
  const html = await Bun.file(
    join(import.meta.dir, "../fixtures/clipboard", `${name}.html`),
  ).text();
  const { blocks } = readHtml(html);
  if (!blocks) return null;
  const doc = Node.fromJSON(promptSchema(), { type: "doc", content: blocks });
  doc.check();
  return promptMarkdown(doc).text;
}

const EXPECTED: Record<string, string> = {
  "google-docs": [
    "# Release plan",
    "",
    "Ship it **before Friday** *if possible* ~~next week~~",
    "- Build",
    "  - [CI](https://example.com/ci)",
    "- Announce",
  ].join("\n"),
  "google-sheets": [
    "| Name | Note |",
    "| --- | --- |",
    "| a\\|b | first line<br>second line |",
    "| total | 42 |",
  ].join("\n"),
  excel: ["| Item | Price |", "| --- | --- |", "| **Disk** | *10* |", "| merged |  |"].join("\n"),
  word: [
    "## Findings",
    "",
    "The **cache** is *cold*.",
    "",
    "- Measure first",
    "  - then profile",
    "1. Fix",
  ].join("\n"),
  libreoffice: [
    "# Notes",
    "",
    "Keep it **small**, see [docs](https://example.com/a%281%29).",
    "",
    "3. three",
    "4. four",
    "",
    "| k | v |",
    "| --- | --- |",
    "| a | *1* |",
  ].join("\n"),
  notion: [
    "## Todo",
    "",
    "- [x] done",
    "- [ ] open `bun run check`",
    "> Quoted **line**",
    "",
    "```typescript",
    "const a = 1;",
    "  const b = 2;",
    "```",
  ].join("\n"),
  "web-page": [
    "First paragraph with a bad link and a [good link](https://example.com/q?a=1).",
    "",
    "**Second** paragraph.",
    "",
    "---",
  ].join("\n"),
  github: [
    "### Steps",
    "",
    "- [ ] reproduce",
    "",
    "```shell",
    "bun test",
    "bun run check",
    "```",
    "",
    "| Flag | Default |",
    "| --- | --- |",
    "| `--fast` | off |",
  ].join("\n"),
  chatgpt: [
    "Use **memo**:",
    "",
    "```python",
    "def f():",
    "    return 1",
    "```",
    "",
    "1. first",
    "2. second",
    "   - inner",
  ].join("\n"),
  claude: [
    "Here is the *whole* fix:",
    "",
    "```rust",
    "fn main() {",
    '    println!("*");',
    "}",
    "```",
  ].join("\n"),
};

describe("pasted HTML", () => {
  for (const [name, markdown] of Object.entries(EXPECTED)) {
    it(`keeps the structure copied from ${name}`, async () => {
      expect(await paste(name)).toBe(markdown);
    });
  }

  it("leaves a code editor's colours to the plain text", async () => {
    expect(await paste("vscode")).toBeNull();
  });

  it("says nothing about plain paragraphs and tells a picture from text", () => {
    expect(readHtml("<p>one</p><div>two<br>three</div>")).toEqual({
      blocks: null,
      hasText: true,
      hasTable: false,
    });
    expect(readHtml('<img src="https://example.com/a.png" alt="shot">').hasText).toBe(false);
  });
});

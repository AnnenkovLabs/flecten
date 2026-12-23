import { beforeEach, describe, expect, test } from "bun:test";
import { getSchema } from "@tiptap/core";
import { Node } from "@tiptap/pm/model";
import type { GitStatus } from "../../shared/git";
import { commandTag, decorateCommand } from "../../ui/src/lib/composer/command-tag";
import {
  clearComposerDraft,
  composerDrafts,
  writeComposerDraft,
} from "../../ui/src/lib/composer/drafts.svelte";
import { rememberFormatted } from "../../ui/src/lib/composer/formatted";
import {
  formattedDoc,
  type MentionSpan,
  promptContent,
  promptDoc,
  promptSnapshot,
  sentDoc,
} from "../../ui/src/lib/composer/prompt-document";
import { promptExtensions } from "../../ui/src/lib/composer/prompt-schema";
import { quoteInPrompt } from "../../ui/src/lib/composer/quote";
import { parseFileReference } from "../../ui/src/lib/file-text";
import { pullNumber } from "../../ui/src/lib/git/pull-address";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { fileHref, fileTag } from "../../ui/src/lib/link-tags/file-path";
import { shortLinks } from "../../ui/src/lib/link-tags/tag";
import { renderMarkdown, renderMarkdownBlocks } from "../../ui/src/lib/markdown/render";
import { SANITIZE_CONFIG } from "../../ui/src/lib/markdown/sanitize";

const COMMANDS = [{ name: "tides", source: "skill" as const }];

describe("context tags", () => {
  beforeEach(() => setLocale("en"));

  test("code that names a file becomes its tag, other code stays code", () => {
    for (const [code, label] of [
      ["src/app/server.ts:40", "server.ts:40"],
      ["src/[id]/+page.svelte#L10-L20", "+page.svelte:10-20"],
      ["server.ts:3", "server.ts:3"],
      [".github/workflows/ci.yml", "ci.yml"],
      ["ops/Dockerfile", "Dockerfile"],
    ] as const) {
      const tag = fileTag(code);
      if (!tag) throw new Error(`${code} is not a file`);
      expect(tag.label).toBe(label);
      // The viewer reads the same place back from the address.
      const line = Number.parseInt(tag.lines, 10);
      expect(parseFileReference(fileHref(tag))).toEqual({
        path: tag.path,
        ...(line ? { line } : {}),
      });
    }
    for (const code of [
      "server.ts",
      "application/json",
      "bun test a/b.ts",
      "src/**/*.ts",
      "example.com/a.html",
      "localhost:3000",
      "https://example.com/a.ts",
      "src/.../a.ts",
      "dist/",
      "1/2.0",
    ])
      expect(fileTag(code)).toBeNull();
  });

  test("an answer shows files, keeps the words of a link and leaves sentences alone", () => {
    const html = renderMarkdown(
      "`src/a.ts:4` [src/b.css](src/b.css) [the server](src/c.ts) /home/me/d.md. and/or [site](example.com)",
    );
    expect([...html.matchAll(/class="file-chip[^>]*>([^<]*)</g)].map((match) => match[1])).toEqual([
      "a.ts:4",
      "b.css",
      "the server",
      "d.md",
    ]);
    expect(html).toContain("d.md</a>. and/or <a");
  });

  test("the app keeps the address of a file and drops a script", () => {
    const allowed = SANITIZE_CONFIG.ALLOWED_URI_REGEXP;
    for (const href of [
      "src/a.ts",
      "src/a.ts:3-9",
      "a1.ts:3",
      "./a.ts",
      "/home/a.ts",
      "https://a.b",
    ])
      expect(href).toMatch(allowed as RegExp);
    for (const href of ["javascript:alert(1)", "data:text/html,x", "vbscript:x", "file:///etc/a"])
      expect(href).not.toMatch(allowed as RegExp);
  });

  test("short references lead to the repository of the pull request, and only there", () => {
    const text = "Fixes #12, acme/pier#3 by @octo in a1b2c3d4e5, not `#5` or 1234567";
    const [html = ""] = renderMarkdownBlocks(text, false, {
      host: "github.com",
      repo: "acme/harbor",
    });
    expect([...html.matchAll(/href="([^"]*)"/g)].map((match) => match[1])).toEqual([
      "https://github.com/acme/harbor/issues/12",
      "https://github.com/acme/pier/issues/3",
      "https://github.com/octo",
      "https://github.com/acme/harbor/commit/a1b2c3d4e5",
    ]);
    expect(renderMarkdownBlocks(text).join()).not.toContain("href");
  });

  test("a sent message keeps its tags, and editing it brings back the text", () => {
    const text = "Read @src/a.ts now";
    const mentions: MentionSpan[] = [{ start: 5, end: 14, path: "src/a.ts", kind: "file" }];
    rememberFormatted(text, sentDoc({ text, mentions }));
    expect(formattedDoc(text)?.textBetween(0, 10, "\n", "*")).toContain("*");
    expect(promptSnapshot(promptDoc({ text, mentions: [] }))).toEqual({ text, mentions: [] });
    expect(sentDoc({ text: "Read it", mentions: [] })).toBeUndefined();
  });

  test("a known command at the start of a message is a tag", () => {
    expect(commandTag("/tides today", COMMANDS)?.length).toBe(6);
    expect(commandTag("/home is full", COMMANDS)).toBeNull();
    const schema = getSchema(promptExtensions);
    const at = (text: string) =>
      decorateCommand(Node.fromJSON(schema, promptContent(text)), COMMANDS)
        .find()
        .map(({ from, to }) => [from, to]);
    expect(at("/tides today")).toEqual([[1, 7]]);
    expect(at("see /tides")).toEqual([]);
  });

  test("a quoted passage joins the message being written", () => {
    const task = composerDrafts.task;
    writeComposerDraft("Why");
    quoteInPrompt("Terminal", "Berth 4 is taken\nuntil noon\n");
    const draft = composerDrafts.documents[task];
    if (!draft) throw new Error("no draft");
    expect(draft.text).toBe("Why @Berth 4 is taken ");
    expect(draft.mentions).toEqual([
      {
        start: 4,
        end: 21,
        path: "Berth 4 is taken",
        kind: "selection",
        label: "Berth 4 is taken",
        context: {
          kind: "selection",
          source: "Terminal",
          label: "Berth 4 is taken",
          text: "Berth 4 is taken\nuntil noon",
        },
      },
    ]);
    expect(promptSnapshot(promptDoc(draft)).mentions).toHaveLength(1);
    clearComposerDraft(task);
  });

  test("only this repository's pull requests open in the app", () => {
    const remote = { name: "origin", host: "github.com", repo: "acme/harbor" };
    const status = { remote } as GitStatus;
    const base = "https://github.com/Acme/harbor/pull/22";
    expect(pullNumber(status, base, true)).toBe(22);
    expect(pullNumber(status, `${base}/files`)).toBe(22);
    expect(pullNumber(status, `${base}/files`, true)).toBeNull();
    expect(pullNumber(status, `${base}#issuecomment-1`, true)).toBeNull();
    expect(pullNumber(status, "https://github.com/acme/pier/pull/22")).toBeNull();
    expect(pullNumber(null, base)).toBeNull();
  });

  test("a chat title shows labels instead of addresses", () => {
    expect(shortLinks("Look at https://github.com/acme/harbor/pull/22 today")).toBe(
      "Look at PR #22 today",
    );
  });
});

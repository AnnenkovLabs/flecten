import { describe, expect, it } from "bun:test";
import { getSchema, type JSONContent } from "@tiptap/core";
import { Node } from "@tiptap/pm/model";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { rememberFormatted } from "../../ui/src/lib/composer/formatted";
import { copiedSelection, readPromptClipboard } from "../../ui/src/lib/composer/prompt-clipboard";
import {
  type MentionSpan,
  promptContent,
  promptDoc,
  promptSchema,
  promptSnapshot,
} from "../../ui/src/lib/composer/prompt-document";
import { newline } from "../../ui/src/lib/composer/prompt-keys";
import { promptMarkdown, voiceShare } from "../../ui/src/lib/composer/prompt-markdown";
import { promptExtensions } from "../../ui/src/lib/composer/prompt-schema";
import { computeCaretGeometry, snapDevicePx } from "../../ui/src/lib/composer/smooth-caret";
import { popoverPlacement } from "../../ui/src/lib/popover";

const schema = getSchema(promptExtensions);
const build = (...content: JSONContent[]) => Node.fromJSON(schema, { type: "doc", content });
const text = (value: string, ...marks: string[]): JSONContent => ({
  type: "text",
  text: value,
  ...(marks.length ? { marks: marks.map((type) => ({ type })) } : {}),
});
const paragraph = (...content: JSONContent[]): JSONContent => ({ type: "paragraph", content });
const plain = (value: string) => Node.fromJSON(schema, promptContent(value));

describe("composer document", () => {
  it("round-trips literal Markdown, whitespace, duplicate basenames and paths with spaces", () => {
    const source =
      "  2 * 3 * 4 __init__ **not bold**\n\n# not a heading @src/a file.ts\n@tests/a file.ts  \n";
    const mentions: MentionSpan[] = ["src/a file.ts", "tests/a file.ts"].map((path) => {
      const start = source.indexOf(`@${path}`);
      return { start, end: start + path.length + 1, path, kind: "file" };
    });
    const doc = Node.fromJSON(promptSchema(), promptContent(source, mentions));
    expect(promptSnapshot(doc)).toEqual({ text: source, mentions });
    expect(promptSnapshot(plain("@src/code.ts user@example.com")).mentions).toEqual([]);
  });

  it("splits a large text into blocks of whole lines without changing a character", () => {
    const source = `${"line of text\n".repeat(500)}end`;
    const doc = plain(source);
    expect(doc.childCount).toBeGreaterThan(10);
    expect(promptMarkdown(doc).text).toBe(source);
    expect(promptSnapshot(doc).doc).toBeUndefined();
  });

  it("writes marks, blocks, lists and tables as Markdown and keeps chip offsets", () => {
    const chip = { type: "mention", attrs: { path: "a.ts", kind: "file" } };
    const item = (checked: boolean | null, ...content: JSONContent[]) => ({
      type: "listItem",
      attrs: { checked },
      content,
    });
    const cell = (...content: JSONContent[]) => ({ type: "tableCell", content });
    const doc = build(
      { type: "heading", attrs: { level: 2 }, content: [text("Title")] },
      paragraph(text("a "), text("bold ", "bold"), text("both", "bold", "italic"), text(" x")),
      paragraph(text("one\ntwo ", "strike"), text("a`b", "code")),
      {
        type: "bulletList",
        content: [
          item(null, paragraph(text("top ")), {
            type: "orderedList",
            attrs: { start: 9 },
            content: [item(true, paragraph(chip))],
          }),
        ],
      },
      { type: "blockquote", content: [paragraph(text("q\nr "), chip)] },
      { type: "codeBlock", attrs: { language: "md" }, content: [text("```\nx")] },
      {
        type: "table",
        content: [
          { type: "tableRow", content: [cell(text("h|i")), cell(text("j"))] },
          { type: "tableRow", content: [cell(text("1\n2 "), chip)] },
        ],
      },
      paragraph(),
    );
    const out = promptMarkdown(doc);
    expect(out.text).toBe(
      [
        "## Title",
        "a **bold *both*** x",
        "~~one~~",
        "~~two~~ ``a`b``",
        "- top ",
        "  9. [x] @a.ts",
        "> q",
        "> r @a.ts",
        "````md",
        "```",
        "x",
        "````",
        "| h\\|i | j |",
        "| --- | --- |",
        "| 1<br>2 @a.ts |  |",
      ].join("\n"),
    );
    expect(out.mentions.map((m) => out.text.slice(m.start, m.end))).toEqual([
      "@a.ts",
      "@a.ts",
      "@a.ts",
    ]);
  });

  it("counts dictated characters and treats dictation alone as something worth keeping", () => {
    const doc = build(paragraph(text("say ", "dictated"), text("then typed it")));
    expect(voiceShare(promptMarkdown(doc))).toBe(24);
    expect(voiceShare(promptMarkdown(plain("")))).toBe(0);
    expect(promptSnapshot(doc)).toMatchObject({ text: "say then typed it", doc: doc.toJSON() });
  });

  it("restores formatting only from a document that says exactly the same text", () => {
    const doc = build(paragraph(text("hi", "bold")));
    expect(
      promptDoc({ text: "**hi**", mentions: [], doc: doc.toJSON() }).eq(plain("**hi**")),
    ).toBeFalse();
    const forged = promptDoc({ text: "other", mentions: [], doc: doc.toJSON() });
    expect(promptMarkdown(forged).text).toBe("other");
    expect(promptDoc({ text: "**typed**", mentions: [] }).firstChild?.firstChild?.marks).toEqual(
      [],
    );
    rememberFormatted("**hi**", doc.toJSON());
    expect(
      promptDoc({ text: "**hi**", mentions: [] }).firstChild?.firstChild?.marks[0]?.type.name,
    ).toBe("bold");
  });

  it("copies a selection with its formatting and reads it back only against the same text", () => {
    const doc = plain("See this now").type.schema.nodeFromJSON(
      build(paragraph(text("See "), text("this", "bold"), text(" now"))).toJSON(),
    );
    const state = EditorState.create({ doc, selection: TextSelection.create(doc, 5, 9) });
    const copied = copiedSelection(state.selection);
    expect(copied.text).toBe("**this**");
    const raw = JSON.stringify({ ...copied, content: undefined, slice: copied.slice.toJSON() });
    expect(
      readPromptClipboard(doc.type.schema, raw, "**this**")?.slice.content.firstChild?.marks,
    ).toHaveLength(1);
    expect(readPromptClipboard(doc.type.schema, raw, "different")).toBeNull();
    expect(readPromptClipboard(doc.type.schema, "{", "")).toBeNull();
    const chip = { start: 4, end: 9, path: "a.ts", kind: "file" };
    const older = JSON.stringify({ text: "See @a.ts", mentions: [chip] });
    expect(
      readPromptClipboard(doc.type.schema, older, "See @a.ts")?.slice.content.firstChild
        ?.childCount,
    ).toBe(2);
  });

  it("breaks a line the way the block under the caret expects", () => {
    const press = (doc: Node, at: number) => {
      let state = EditorState.create({ doc, selection: TextSelection.create(doc, at) });
      newline(state, (tr) => {
        state = state.apply(tr);
      });
      return promptMarkdown(state.doc).text;
    };
    expect(press(plain("ab"), 2)).toBe("a\nb");
    const list = build({
      type: "bulletList",
      content: [{ type: "listItem", content: [paragraph(text("ab"))] }],
    });
    expect(press(list, 4)).toBe("- a\n- b");
    const code = build({ type: "codeBlock", content: [text("x\n")] });
    // Out of the block onto a line of its own, which is not sent while it stays empty.
    expect(press(code, 3)).toBe("```\nx\n```");
  });
});

describe("composer popovers", () => {
  it("aligns a trailing action menu to its trigger without crossing the viewport edge", () => {
    const viewport = { left: 10, top: 20, width: 360, height: 360 };
    const trigger = { left: 232, right: 260, top: 56, bottom: 84 };
    const place = (right: number) =>
      popoverPlacement({ ...trigger, right }, viewport, 212, 200, "below", "end");
    expect(place(260)).toEqual({ left: 48, top: 92, width: 212, maxHeight: 200 });
    expect(place(164).left).toBe(18);
    expect(place(368).left).toBe(150);
  });

  it("flips below a high anchor, clamps horizontally and follows a smaller visible viewport", () => {
    expect(
      popoverPlacement(
        { left: 1120, top: 100, bottom: 140 },
        { left: 0, top: 0, width: 1180, height: 640 },
        328,
        360,
      ),
    ).toEqual({ left: 844, top: 148, width: 328, maxHeight: 360 });
    const viewport = { left: 50, top: 80, width: 300, height: 240 };
    const placement = popoverPlacement({ left: 120, top: 280, bottom: 310 }, viewport, 328, 360);
    expect(placement).toEqual({ left: 58, top: 88, width: 284, maxHeight: 184 });
    expect(popoverPlacement({ left: 500, top: 900, bottom: 940 }, viewport, 328, 360)).toEqual({
      left: 58,
      top: 88,
      width: 284,
      maxHeight: 224,
    });
  });
});

describe("smooth caret geometry", () => {
  it("snaps coordinates to device pixels and computes relative caret bounds", () => {
    expect(snapDevicePx(10.33, 2)).toBe(10.5);
    expect(snapDevicePx(10.33, 1)).toBe(10);
    expect(snapDevicePx(10.33, 0)).toBe(10);

    expect(
      computeCaretGeometry(
        { left: 120.4, top: 210.2, bottom: 232.2 },
        { left: 100, top: 200, bottom: 300 },
        { left: 100, top: 200, bottom: 280 },
        24,
        2,
      ),
    ).toEqual({ x: 20.5, y: 10, height: 22, visible: true });
  });

  it("uses fallback height for collapsed rects and hides carets scrolled out of view", () => {
    expect(
      computeCaretGeometry(
        { left: 110, top: 210, bottom: 210 },
        { left: 100, top: 200, bottom: 300 },
        { left: 100, top: 200, bottom: 280 },
        24,
        1,
      ),
    ).toEqual({ x: 10, y: 10, height: 24, visible: true });

    expect(
      computeCaretGeometry(
        { left: 110, top: 290, bottom: 312 },
        { left: 100, top: 200, bottom: 300 },
        { left: 100, top: 200, bottom: 280 },
        24,
        1,
      ).visible,
    ).toBe(false);
  });
});

import { describe, expect, test } from "bun:test";
import { markdown } from "@codemirror/lang-markdown";
import { type ChangeSpec, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { GFM } from "@lezer/markdown";
import {
  blocks,
  duplicateBlock,
  moveBlock,
  patch,
  turnInto,
} from "../../ui/src/lib/atlas/editor-blocks";
import { applyMark, toggleMark, writeLink } from "../../ui/src/lib/atlas/editor-inline";
import { parseTable, setCell } from "../../ui/src/lib/atlas/editor-table";
import { type PreviewHost, preview } from "../../ui/src/lib/atlas/preview";

const state = (doc: string, anchor = 0, head = anchor) =>
  EditorState.create({
    doc,
    selection: { anchor, head },
    extensions: [markdown({ extensions: [GFM] })],
  });
const apply = (from: EditorState, changes: ChangeSpec) =>
  from.update({ changes }).state.doc.toString();

describe("Atlas editor text operations", () => {
  const page = "# Title\n\nFirst paragraph.\n\n- one\n  - nested\n- two\n\nLast.";

  test("a list item with its nested items is one block", () => {
    const from = state(page);
    expect(blocks(from).map((b) => from.sliceDoc(b.from, b.to))).toEqual([
      "# Title",
      "First paragraph.",
      "- one\n  - nested",
      "- two",
      "Last.",
    ]);
  });

  test("moving keeps separators and never merges text into a list", () => {
    const from = state(page);
    expect(apply(from, moveBlock(from, 3, 2)?.changes ?? [])).toBe(
      "# Title\n\nFirst paragraph.\n\n- two\n- one\n  - nested\n\nLast.",
    );
    expect(apply(from, moveBlock(from, 4, 3)?.changes ?? [])).toBe(
      "# Title\n\nFirst paragraph.\n\n- one\n  - nested\n\nLast.\n\n- two",
    );
    expect(moveBlock(from, 1, 2)).toBeUndefined();
  });

  test("the preview numbers each ordered list from its first number", () => {
    const from = EditorState.create({
      doc: "3. a\n3. b\n   7. c\n   7. d\n3. e",
      extensions: [
        markdown({ extensions: [GFM] }),
        preview({ pages: () => [] } as unknown as PreviewHost),
      ],
    });
    const labels: string[] = [];
    for (const set of from.facet(EditorView.decorations))
      if (typeof set !== "function")
        set.between(0, from.doc.length, (_from, _to, value) => {
          if (value.spec.widget?.kind === "number") labels.push(value.spec.widget.label);
        });
    expect(labels).toEqual(["3.", "4.", "7.", "8.", "5."]);
  });

  test("moved ordered items keep the numbering of their places", () => {
    const from = state("1. a\n2. b");
    expect(apply(from, moveBlock(from, 1, 0)?.changes ?? [])).toBe("1. b\n2. a");
  });

  test("duplicate copies the block below itself", () => {
    const from = state(page);
    const block = blocks(from)[1];
    if (!block) throw new Error("no block");
    expect(apply(from, duplicateBlock(from, block).changes)).toContain(
      "First paragraph.\n\nFirst paragraph.\n\n- one",
    );
  });

  test("turn into swaps the prefix, and back", () => {
    const from = state("alpha\nbeta");
    const numbered = apply(from, turnInto(from, 0, from.doc.length, "number"));
    expect(numbered).toBe("1. alpha\n2. beta");
    const heading = state("- [x] done");
    expect(apply(heading, turnInto(heading, 0, 0, "h2"))).toBe("## done");
    const item = state("- a\n- b", 6);
    expect(apply(item, turnInto(item, 6, 6, "text"))).toBe("- a\n\nb");
  });

  test("bold twice returns the original text", () => {
    const from = state("make this bold", 5, 9);
    const once = from.update(toggleMark(from, "StrongEmphasis")).state;
    expect(once.doc.toString()).toBe("make **this** bold");
    const twice = once.update(toggleMark(once, "StrongEmphasis")).state;
    expect(twice.doc.toString()).toBe("make this bold");
  });

  test("a cell edit rewrites only that cell and escapes pipes", () => {
    const source = "| a | b\\|c |\n|:--|---|\n| 1 |   |";
    const table = parseTable(source);
    expect(table.rows[0]?.cells.map((c) => c.text)).toEqual(["a", "b|c"]);
    const change = setCell(table, 1, 1, "x|y");
    expect(change && apply(state(source), change)).toBe("| a | b\\|c |\n|:--|---|\n| 1 | x\\|y |");
  });

  test("bytes outside the edit stay as they were in CRLF text", () => {
    const raw = "---\r\nx: 1\r\n---\r\n| a |\r\n|---|\r\n| 1 |\r\ntail  \r\n";
    const from = state(raw.split("\r\n").join("\n"));
    const at = from.doc.toString().indexOf("1 |");
    const changes = from.changes({ from: at, to: at + 1, insert: "2\n3" });
    expect(patch(raw, changes)).toBe(raw.replace("| 1 |", "| 2\r\n3 |"));
  });
});

describe("Atlas toolbar actions at a bare caret", () => {
  test("a mark takes the word, or writes a selected sample", () => {
    const word = state("say hello", 6);
    expect(apply(word, applyMark(word, "StrongEmphasis", "Bold").changes)).toBe("say **hello**");
    const nothing = state("", 0);
    const sample = applyMark(nothing, "StrongEmphasis", "Bold");
    expect(apply(nothing, sample.changes)).toBe("**Bold**");
    expect(sample.selection).toEqual({ anchor: 2, head: 6 });
  });

  test("a link gets a new address, or is written from the address alone", () => {
    const linked = state("[a](https://old.test)", 1);
    expect(apply(linked, writeLink(linked, "new.test")?.changes ?? [])).toBe(
      "[a](https://new.test)",
    );
    const empty = state("", 0);
    expect(apply(empty, writeLink(empty, "a.test")?.changes ?? [])).toBe(
      "[a.test](https://a.test)",
    );
  });

  test("a list started under a paragraph does not turn it into a heading", () => {
    const from = state("text\n", 5);
    expect(apply(from, turnInto(from, 5, 5, "bullet"))).toBe("text\n\n- ");
  });
});

import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import type { MarkdownConfig } from "@lezer/markdown";
import { Diagram, Media, Spacer, Task } from "./widgets";

export const wiki: MarkdownConfig = {
  defineNodes: ["WikiLink"],
  parseInline: [
    {
      name: "WikiLink",
      before: "Link",
      parse(cx, next, pos) {
        if (next !== 91 || cx.char(pos + 1) !== 91) return -1;
        for (let i = pos + 2; i < cx.end; i++) {
          if (cx.char(i) === 10 || cx.char(i) === 91) return -1;
          if (cx.char(i) === 93 && cx.char(i + 1) === 93 && i > pos + 2)
            return cx.addElement(cx.elt("WikiLink", pos, i + 2));
        }
        return -1;
      },
    },
  ],
};
const styles: Record<string, string> = {
  StrongEmphasis: "strong",
  Emphasis: "italic",
  Strikethrough: "strike",
  InlineCode: "inline",
  Link: "link",
};
const markers = new Set([
  "HeaderMark",
  "EmphasisMark",
  "StrikethroughMark",
  "CodeMark",
  "LinkMark",
  "QuoteMark",
]);
const headings = new Map([
  ["ATXHeading1", 1],
  ["ATXHeading2", 2],
  ["ATXHeading3", 3],
  ["SetextHeading1", 1],
  ["SetextHeading2", 2],
]);
export function preview(file: string, exists: (target: string) => boolean) {
  const focus = StateEffect.define<boolean>();
  const focused = StateField.define({
    create: () => false,
    update: (old, tr) => tr.effects.find((effect) => effect.is(focus))?.value ?? old,
  });
  function decorate(state: EditorState) {
    const { doc, selection } = state;
    const ranges: Range<Decoration>[] = [];
    function mark(from: number, to: number, style: string, attributes?: Record<string, string>) {
      if (to > from)
        ranges.push(
          Decoration.mark({ class: `at-${style}`, ...(attributes ? { attributes } : {}) }).range(
            from,
            to,
          ),
        );
    }
    const hide = (from: number, to: number) => {
      if (to > from) ranges.push(Decoration.replace({}).range(from, to));
    };
    function lines(from: number, to: number, style: string) {
      for (let i = doc.lineAt(from).number; i <= doc.lineAt(to).number; i++) {
        ranges.push(Decoration.line({ class: `at-${style}` }).range(doc.line(i).from));
      }
    }
    const active = (from: number, to: number) =>
      state.field(focused) &&
      selection.ranges.some((r) => r.from <= doc.lineAt(to).to && r.to >= doc.lineAt(from).from);
    syntaxTree(state).iterate({
      enter(ref) {
        const { from, to, name, node } = ref;
        const editing = active(from, to);
        const text = () => doc.sliceString(from, to);
        const style = styles[name];
        if (style) mark(from, to, style);
        const heading = headings.get(name);
        if (heading) lines(from, to, `h${heading}`);
        if (markers.has(name) && !editing) {
          const space =
            (name === "HeaderMark" || name === "QuoteMark") && doc.sliceString(to, to + 1) === " ";
          hide(from, space ? to + 1 : to);
        }
        switch (name) {
          case "WikiLink": {
            const target = text().slice(2, -2);
            if (!editing) {
              hide(from, from + 2);
              hide(to - 2, to);
            }
            mark(from, to, exists(target) ? "link" : "missing", { "data-wiki": target });
            break;
          }
          case "Link": {
            const url = node.getChild("URL");
            if (url) mark(from, to, "link", { "data-href": doc.sliceString(url.from, url.to) });
            break;
          }
          case "URL":
            if (!editing && node.parent?.name === "Link") hide(from, to);
            break;
          case "Blockquote":
            lines(from, to, "quote");
            break;
          case "ListItem":
            lines(from, doc.lineAt(from).to, "list");
            break;
          case "ListMark":
            if (node.parent?.getChild("Task")) hide(from, Math.min(to + 1, doc.lineAt(from).to));
            break;
          case "TaskMarker":
            ranges.push(
              Decoration.replace({ widget: new Task(from + 1, text()[1] !== " ") }).range(from, to),
            );
            break;
          case "HorizontalRule":
            if (!editing) {
              lines(from, to, "rule");
              hide(from, to);
            }
            break;
          case "Image": {
            const url = node.getChild("URL");
            if (url)
              ranges.push(
                Decoration.widget({
                  widget: new Media(doc.sliceString(url.from, url.to), file),
                  block: true,
                  side: 1,
                }).range(doc.lineAt(to).to),
              );
            break;
          }
          case "FencedCode": {
            const info = node.getChild("CodeInfo");
            const body = node.getChild("CodeText");
            if (!editing && info && body && doc.sliceString(info.from, info.to) === "mermaid") {
              ranges.push(
                Decoration.replace({
                  block: true,
                  widget: new Diagram(doc.sliceString(body.from, body.to)),
                }).range(from, to),
              );
              return false;
            }
            lines(from, to, "fence");
            if (info) mark(info.from, info.to, "language");
            break;
          }
          case "Table": {
            lines(from, to, "table");
            const rows = [];
            const widths: number[] = [];
            for (let i = doc.lineAt(from).number; i <= doc.lineAt(to).number; i++) {
              const row = doc.line(i);
              const cells: number[] = [row.from];
              for (let j = 0; j < row.length; j++) {
                if (row.text[j] === "\\") j++;
                else if (row.text[j] === "|") cells.push(row.from + j + 1);
              }
              for (let j = 1; j < cells.length; j++)
                widths[j] = Math.max(widths[j] ?? 0, (cells[j] ?? 0) - (cells[j - 1] ?? 0));
              rows.push(cells);
            }
            for (const cells of rows)
              cells.forEach((end, j) => {
                const extra = (widths[j] ?? 0) - end + (cells[j - 1] ?? 0);
                if (extra > 0)
                  ranges.push(
                    Decoration.widget({ widget: new Spacer(extra), side: -1 }).range(end - 1),
                  );
              });
            return false;
          }
        }
      },
    });
    return Decoration.set(ranges, true);
  }
  return [
    focused,
    EditorView.focusChangeEffect.of((_, value) => focus.of(value)),
    StateField.define({
      create: decorate,
      update: (old, tr) =>
        tr.docChanged ||
        tr.selection ||
        tr.effects.length ||
        syntaxTree(tr.startState) !== syntaxTree(tr.state)
          ? decorate(tr.state)
          : old,
      provide: (field) => EditorView.decorations.from(field),
    }),
  ];
}

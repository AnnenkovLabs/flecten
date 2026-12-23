// Live preview: decorations over the raw Markdown. The document itself is never touched.
import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { t } from "../i18n.svelte";
import { inCode, linePrefix } from "./editor-blocks";
import { TableBlock, type TableHost } from "./editor-table-view";
import { type PageLink, resolvePage } from "./links";
import { CodeHeader, Diagram, Marker, Media, PageChip, Rule } from "./widgets";

export { wiki } from "./editor-wiki";

/** The person is in this editor: in its text or one of its menus. */
export const engage = StateEffect.define<boolean>();
/** Page titles or icons changed. */
export const repaint = StateEffect.define<null>();
export const engaged = StateField.define({
  create: () => false,
  update: (old, tr) => tr.effects.find((effect) => effect.is(engage))?.value ?? old,
});

const styles: Record<string, string> = {
  StrongEmphasis: "strong",
  Emphasis: "italic",
  Strikethrough: "strike",
  InlineCode: "inline",
};
const headings: Record<string, number> = {
  ATXHeading1: 1,
  ATXHeading2: 2,
  ATXHeading3: 3,
  ATXHeading4: 3,
  ATXHeading5: 3,
  ATXHeading6: 3,
  SetextHeading1: 1,
  SetextHeading2: 2,
};
const bullets = ["•", "◦", "▪"];

export interface PreviewHost extends Omit<TableHost, "page"> {
  pages: () => PageLink[];
}

export const touches = (state: EditorState, from: number, to: number) =>
  state.field(engaged) && state.selection.ranges.some((r) => r.from <= to && r.to >= from);

/**
 * The displayed number of an ordered item: the list's first number plus its position.
 * Items are remembered, so one pass over a list walks back one step per item.
 */
function ordinals(state: EditorState) {
  const known = new Map<number, number>();
  return (markFrom: number) => {
    let node: SyntaxNode | null = syntaxTree(state).resolveInner(markFrom, 1);
    while (node && node.name !== "ListItem") node = node.parent;
    if (!node) return "1.";
    let at = node;
    const unknown: number[] = [];
    while (!known.has(at.from) && at.prevSibling?.name === "ListItem") {
      unknown.push(at.from);
      at = at.prevSibling;
    }
    let number =
      known.get(at.from) ?? Number.parseInt(state.doc.sliceString(at.from, at.from + 9), 10);
    known.set(at.from, number);
    for (const from of unknown.reverse()) known.set(from, ++number);
    return `${number}.`;
  };
}

export function preview(host: PreviewHost) {
  const table: TableHost = {
    ...host,
    page: (target) => resolvePage(host.pages(), target),
  };
  function decorate(state: EditorState) {
    const { doc, selection } = state;
    const ranges: Range<Decoration>[] = [];
    const atomic: Range<Decoration>[] = [];
    const marked = new Set<number>();
    const classes = new Map<number, Set<string>>();
    function line(pos: number, ...names: string[]) {
      const from = doc.lineAt(pos).from;
      const set = classes.get(from) ?? new Set();
      for (const name of names) set.add(name);
      classes.set(from, set);
    }
    function lines(from: number, to: number, name: string) {
      for (let i = doc.lineAt(from).number; i <= doc.lineAt(to).number; i++)
        line(doc.line(i).from, name);
    }
    const mark = (from: number, to: number, name: string, attributes?: Record<string, string>) => {
      if (to > from)
        ranges.push(
          Decoration.mark({ class: `at-${name}`, ...(attributes ? { attributes } : {}) }).range(
            from,
            to,
          ),
        );
    };
    const hide = (from: number, to: number) => {
      if (to > from) ranges.push(Decoration.replace({}).range(from, to));
    };
    const prefixLines = (from: number, to: number) => {
      for (let i = doc.lineAt(from).number; i <= doc.lineAt(to).number; i++) marked.add(i);
    };
    syntaxTree(state).iterate({
      enter(ref) {
        const { from, to, name, node } = ref;
        const style = styles[name];
        if (style) mark(from, to, style);
        const level = headings[name];
        if (level) line(from, `h${level}`);
        const parent = node.parent;
        // Marks show for a caret beside them; a selection keeps the text as it reads.
        const shown = () =>
          !!parent && selection.main.empty && touches(state, parent.from, parent.to);
        switch (name) {
          case "EmphasisMark":
          case "StrikethroughMark":
            if (!shown()) hide(from, to);
            break;
          case "CodeMark":
            if (parent?.name === "InlineCode" && !shown()) hide(from, to);
            break;
          case "Escape":
            if (!touches(state, from, to)) hide(from, from + 1);
            break;
          case "LinkMark":
          case "URL":
          case "LinkTitle":
            // Plain brackets parse as a link with no address: they stay as text.
            if (
              (parent?.name === "Link" && parent.getChild("URL")) ||
              (name === "LinkMark" && parent?.name === "Autolink")
            )
              if (!shown()) hide(from, to);
            break;
          case "HeaderMark":
            if (parent?.name.startsWith("ATX")) {
              prefixLines(from, from);
              // Closing `##` after the text.
              if (from > parent.from && !shown()) hide(from, to);
            } else if (!shown()) hide(from, to);
            break;
          case "ListMark":
          case "QuoteMark":
            prefixLines(from, from);
            if (name === "QuoteMark") line(from, "quote");
            break;
          case "ListItem":
            prefixLines(from, to);
            break;
          case "Blockquote":
            lines(from, to, "quote");
            break;
          case "WikiLink": {
            const target = doc.sliceString(from + 2, to - 2);
            const page = resolvePage(host.pages(), target);
            // A chip like a mention: the caret steps over it whole and shows the source only inside.
            const inside =
              state.field(engaged) &&
              selection.ranges.some((r) => r.empty && r.from > from && r.from < to);
            if (inside) mark(from, to, page ? "link" : "missing", { "data-wiki": target });
            else {
              const chip = Decoration.replace({
                widget: new PageChip(target, page, host.open),
              }).range(from, to);
              ranges.push(chip);
              atomic.push(chip);
            }
            return false;
          }
          case "Link": {
            const url = node.getChild("URL");
            if (url) mark(from, to, "link", { "data-href": doc.sliceString(url.from, url.to) });
            break;
          }
          case "Image": {
            const url = node.getChild("URL");
            if (!url) break;
            const widget = new Media(doc.sliceString(url.from, url.to), host.file);
            if (touches(state, from, to))
              ranges.push(Decoration.widget({ widget, side: 1 }).range(to));
            else {
              ranges.push(Decoration.replace({ widget }).range(from, to));
              return false;
            }
            break;
          }
          case "HorizontalRule":
            if (!touches(state, from, to))
              ranges.push(Decoration.replace({ widget: new Rule() }).range(from, to));
            break;
          case "CodeBlock":
            lines(from, to, "fence");
            break;
          case "FencedCode": {
            const first = doc.lineAt(from);
            const last = doc.lineAt(to);
            const open = touches(state, first.from, last.to);
            const info = node.getChild("CodeInfo");
            const language = info ? doc.sliceString(info.from, info.to) : "";
            const body = node.getChild("CodeText");
            if (!open && body && language === "mermaid" && parent?.name === "Document") {
              ranges.push(
                Decoration.replace({
                  block: true,
                  widget: new Diagram(doc.sliceString(body.from, body.to)),
                }).range(first.from, last.to),
              );
              return false;
            }
            lines(from, to, "fence");
            line(first.from, "fence-first");
            line(last.from, "fence-last");
            const marks = node.getChildren("CodeMark");
            const close = marks[1];
            if (!open) {
              hide(marks[0]?.from ?? from, first.to);
              if (close) {
                hide(close.from, doc.lineAt(close.from).to);
                line(close.from, "fence-end");
              }
              line(first.from, "fence-start");
            }
            ranges.push(
              Decoration.widget({ widget: new CodeHeader(language), side: 1 }).range(first.to),
            );
            return false;
          }
          case "Table": {
            // ponytail: a table inside a list or a quote stays as source; render it when needed.
            if (parent?.name !== "Document") {
              lines(from, to, "fence");
              return false;
            }
            const start = doc.lineAt(from).from;
            const end = doc.lineAt(to).to;
            ranges.push(
              Decoration.replace({
                block: true,
                widget: new TableBlock(doc.sliceString(start, end), host.pages(), table),
              }).range(start, end),
            );
            return false;
          }
        }
      },
    });
    const ordinal = ordinals(state);
    for (const number of marked) {
      const at = doc.line(number);
      const prefix = linePrefix(state, at);
      if (prefix.end === at.from) continue;
      const list = prefix.kind === "bullet" || prefix.kind === "number" || prefix.kind === "todo";
      let widget: Marker | undefined;
      if (prefix.kind === "bullet")
        widget = new Marker("bullet", bullets[(prefix.depth - 1) % bullets.length] ?? "•");
      else if (prefix.kind === "number") widget = new Marker("number", ordinal(prefix.markFrom));
      else if (prefix.kind === "todo") widget = new Marker("todo", "", prefix.checked);
      const replace = Decoration.replace(widget ? { widget } : {}).range(at.from, prefix.end);
      ranges.push(replace);
      atomic.push(replace);
      if (prefix.depth) {
        line(at.from, list ? "li" : "continuation", `depth-${Math.min(prefix.depth, 8)}`);
        if (prefix.checked) line(at.from, "done");
      }
    }
    const { main } = selection;
    const current = doc.lineAt(main.head);
    let hint: string | undefined;
    if (state.field(engaged) && main.empty && !current.length && doc.length)
      if (!inCode(state, current.from)) hint = t("Type / for blocks");
    if (hint) line(current.from, "hint");
    for (const [from, names] of classes)
      ranges.push(
        Decoration.line({
          class: [...names].map((name) => `at-${name}`).join(" "),
          ...(hint && from === current.from ? { attributes: { "data-hint": hint } } : {}),
        }).range(from),
      );
    return { all: Decoration.set(ranges, true), atomic: Decoration.set(atomic, true) };
  }
  const field = StateField.define({
    create: decorate,
    update: (old, tr) =>
      tr.docChanged ||
      tr.selection ||
      tr.effects.length ||
      syntaxTree(tr.startState) !== syntaxTree(tr.state)
        ? decorate(tr.state)
        : old,
    provide: (self) => [
      EditorView.decorations.from(self, (value) => value.all),
      EditorView.atomicRanges.of((view) => view.state.field(self).atomic),
    ],
  });
  return [engaged, field];
}

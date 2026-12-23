// A Markdown table as a real table. Cells edit the source text in place.
import { redo, undo } from "@codemirror/commands";
import { type EditorView, WidgetType } from "@codemirror/view";
import { GFM, parser } from "@lezer/markdown";
import { t } from "../i18n.svelte";
import { replaceRange, treeOf } from "./editor-blocks";
import { glyph } from "./editor-icons";
import {
  addColumn,
  addRow,
  type Change,
  parseTable,
  removeColumn,
  removeRow,
  setCell,
  type Table,
} from "./editor-table";
import { wiki } from "./editor-wiki";
import { control, mediaImage, openLink, pageChip } from "./widgets";

export interface TableHost {
  file: string;
  page: (target: string) => Parameters<typeof pageChip>[1];
  open: (target: string) => void;
  menu: (anchor: HTMLElement, items: { label: string; run: () => void }[]) => void;
}

const inline = parser.configure([GFM, wiki]);
const tags: Record<string, string> = {
  StrongEmphasis: "strong",
  Emphasis: "em",
  Strikethrough: "s",
  InlineCode: "code",
};

/** The cell's inline Markdown as DOM: marks hidden, links live. */
function render(cell: HTMLElement, source: string, host: TableHost) {
  type Node = ReturnType<typeof inline.parse>["topNode"];
  const build = (node: Node, into: HTMLElement, from: number, to: number) => {
    let at = from;
    for (let child = node.firstChild; child; child = child.nextSibling) {
      if (child.from < from || child.to > to) continue;
      into.append(source.slice(at, child.from));
      at = child.to;
      const { name } = child;
      if (name.endsWith("Mark")) continue;
      if (name === "WikiLink") {
        const target = source.slice(child.from + 2, child.to - 2);
        into.append(pageChip(target, host.page(target), host.open));
      } else if (name === "Image") {
        const url = child.getChild("URL");
        if (url) into.append(mediaImage(source.slice(url.from, url.to), host.file));
      } else if (name === "Link" && child.getChild("URL")) {
        const url = child.getChild("URL") as Node;
        const [open, close] = child.getChildren("LinkMark");
        const link = document.createElement("a");
        link.className = "at-link";
        link.dataset.href = source.slice(url.from, url.to);
        if (open && close) build(child, link, open.to, close.from);
        into.append(link);
      } else if (name === "URL") into.append(source.slice(child.from, child.to));
      else {
        const element = tags[name] ? document.createElement(tags[name]) : into;
        build(child, element, child.from, child.to);
        if (element !== into) into.append(element);
      }
    }
    into.append(source.slice(at, to));
  };
  cell.replaceChildren();
  build(inline.parse(source).topNode, cell, 0, source.length);
}

function caretEnd(cell: HTMLElement) {
  const selection = cell.ownerDocument.getSelection();
  selection?.selectAllChildren(cell);
  selection?.collapseToEnd();
}

/** The table that starts at the widget, read from the current document. */
function read(view: EditorView, wrap: HTMLElement) {
  const from = view.posAtDOM(wrap);
  let node = treeOf(view.state).resolveInner(from, 1);
  while (node.name !== "Table" && node.parent) node = node.parent;
  if (node.name !== "Table") return;
  const { doc } = view.state;
  const start = doc.lineAt(node.from).from;
  return parseTable(doc.sliceString(start, doc.lineAt(node.to).to), start);
}

export function focusCell(wrap: Element, row: number, column: number) {
  const cell = wrap.querySelectorAll("tr")[row]?.querySelectorAll<HTMLElement>(".at-cell")[column];
  if (!cell) return false;
  cell.focus();
  caretEnd(cell);
  return true;
}

/** Puts the caret on the line next to a table, adding one at the edge of the document. */
function leave(view: EditorView, table: Table, down: boolean) {
  const { doc } = view.state;
  if (down) {
    if (table.to >= doc.length)
      view.dispatch({ changes: { from: table.to, insert: "\n\n" }, userEvent: "input" });
    view.dispatch({ selection: { anchor: table.to + (table.to >= doc.length ? 2 : 1) } });
  } else {
    if (!table.from) view.dispatch({ changes: { from: 0, insert: "\n" }, userEvent: "input" });
    view.dispatch({ selection: { anchor: Math.max(0, table.from - 1) } });
  }
  view.focus();
}

function cellMenu(
  view: EditorView,
  wrap: HTMLElement,
  host: TableHost,
  anchor: HTMLElement,
  row: number,
  column: number,
) {
  const item = (label: string, change: (table: Table) => Change | undefined) => ({
    label,
    run: () => {
      const table = read(view, wrap);
      const edit = table && change(table);
      if (edit) view.dispatch({ changes: edit, userEvent: "input" });
      view.focus();
    },
  });
  host.menu(anchor, [
    item(t("Add row"), addRow),
    item(t("Add column"), addColumn),
    ...(row ? [item(t("Delete row"), (table) => removeRow(table, row))] : []),
    item(t("Delete column"), (table) => removeColumn(table, column)),
  ]);
}

function keys(
  view: EditorView,
  wrap: HTMLElement,
  host: TableHost,
  event: KeyboardEvent,
  row: number,
  at: number,
) {
  const table = read(view, wrap);
  if (!table || event.isComposing) return;
  const columns = table.rows[0]?.cells.length ?? 0;
  const last = table.rows.length - 1;
  const mod = event.metaKey || event.ctrlKey;
  const key = event.key.toLowerCase();
  const selection = wrap.ownerDocument.getSelection();
  const caret = selection?.isCollapsed ? selection.anchorOffset : -1;
  const length = (event.target as HTMLElement).textContent?.length ?? 0;
  const go = (r: number, c: number) => {
    if (r < 0) leave(view, table, false);
    else if (r > last) leave(view, table, true);
    else focusCell(wrap, r, c);
  };
  const step = (by: number) => {
    const next = row * columns + at + by;
    if (next < 0) leave(view, table, false);
    else if (next >= (last + 1) * columns) {
      view.dispatch({ changes: addRow(table), userEvent: "input" });
      focusCell(wrap, last + 1, 0);
    } else focusCell(wrap, Math.floor(next / columns), next % columns);
  };
  // The keyboard way to what the hover controls do.
  if (mod && event.key === "/") cellMenu(view, wrap, host, event.target as HTMLElement, row, at);
  else if (mod && (key === "z" || key === "y")) {
    (key === "y" || event.shiftKey ? redo : undo)(view);
  } else if (event.key === "Tab") step(event.shiftKey ? -1 : 1);
  else if (event.key === "Enter") go(row + 1, at);
  else if (event.key === "Escape") leave(view, table, true);
  else if (event.key === "ArrowUp") go(row - 1, at);
  else if (event.key === "ArrowDown") go(row + 1, at);
  else if (event.key === "ArrowLeft" && caret === 0) step(-1);
  else if (
    event.key === "ArrowRight" &&
    caret === length &&
    row * columns + at < (last + 1) * columns - 1
  )
    step(1);
  else return;
  event.preventDefault();
}

function cellElement(
  view: EditorView,
  wrap: HTMLElement,
  host: TableHost,
  row: number,
  at: number,
) {
  const cell = document.createElement("div");
  cell.className = "at-cell";
  cell.setAttribute("contenteditable", "plaintext-only");
  cell.setAttribute("role", "textbox");
  cell.setAttribute("aria-label", t("Row {0}, column {1}", [row + 1, at + 1]));
  const value = () => read(view, wrap)?.rows[row]?.cells[at]?.text ?? "";
  cell.onfocus = () => {
    cell.textContent = value();
    caretEnd(cell);
  };
  cell.onblur = () => {
    if (cell.isConnected) render(cell, value(), host);
  };
  cell.oninput = () => {
    const table = read(view, wrap);
    const change = table && setCell(table, row, at, cell.textContent ?? "");
    if (!change) return;
    view.dispatch({
      changes: replaceRange(view.state, change.from, change.to, change.insert),
      userEvent: "input.type",
    });
  };
  cell.onkeydown = (event) => keys(view, wrap, host, event, row, at);
  cell.onmousedown = (event) => {
    const link = (event.target as Element).closest<HTMLElement>("[data-href]");
    if (link && cell.ownerDocument.activeElement !== cell) {
      event.preventDefault();
      openLink(link.dataset.href);
    }
  };
  return cell;
}

function fill(view: EditorView, wrap: HTMLElement, source: string, host: TableHost) {
  const table = parseTable(source);
  const body = wrap.querySelector("table") as HTMLTableElement;
  const columns = table.rows[0]?.cells.length ?? 0;
  const shape = `${table.rows.length}x${columns}`;
  if (wrap.dataset.shape !== shape) {
    wrap.dataset.shape = shape;
    // Removing a focused cell blurs it in the middle of a view update.
    for (const cell of body.querySelectorAll<HTMLElement>(".at-cell")) cell.onblur = null;
    body.replaceChildren();
    table.rows.forEach((_, row) => {
      const tr = body.insertRow();
      for (let at = 0; at < columns; at++) {
        const box = document.createElement(row ? "td" : "th");
        box.append(cellElement(view, wrap, host, row, at));
        if (!row) box.append(tableMenu(view, wrap, host, "column", at));
        else if (!at) box.append(tableMenu(view, wrap, host, "row", row));
        tr.append(box);
      }
    });
  }
  table.rows.forEach((row, r) => {
    body.rows[r]?.querySelectorAll<HTMLElement>(".at-cell").forEach((cell, c) => {
      const text = row.cells[c]?.text ?? "";
      if (cell.ownerDocument.activeElement !== cell) render(cell, text, host);
      else if (cell.textContent?.trim() !== text) {
        cell.textContent = text;
        caretEnd(cell);
      }
    });
  });
}

function tableMenu(
  view: EditorView,
  wrap: HTMLElement,
  host: TableHost,
  kind: "column" | "row",
  index: number,
) {
  const label = kind === "column" ? t("Column options") : t("Row options");
  const button = control(label, `at-table-menu at-table-menu-${kind}`, () => {
    const remove = () => {
      const table = read(view, wrap);
      if (!table) return;
      const change = kind === "column" ? removeColumn(table, index) : removeRow(table, index);
      if (change) view.dispatch({ changes: change, userEvent: "delete" });
      view.focus();
    };
    host.menu(button, [
      { label: kind === "column" ? t("Delete column") : t("Delete row"), run: remove },
    ]);
  });
  button.append(glyph("more", 15));
  return button;
}

export class TableBlock extends WidgetType {
  constructor(
    readonly source: string,
    readonly pages: unknown,
    readonly host: TableHost,
  ) {
    super();
  }
  override eq(other: TableBlock) {
    return other.source === this.source && other.pages === this.pages;
  }
  toDOM(view: EditorView) {
    const wrap = document.createElement("div");
    wrap.className = "at-table";
    const scroll = document.createElement("div");
    scroll.className = "at-table-scroll";
    scroll.append(document.createElement("table"));
    const add = (label: string, kind: string, change: (table: Table) => Change) => {
      const button = control(label, `at-table-add at-table-add-${kind}`, () => {
        const table = read(view, wrap);
        if (table) view.dispatch({ changes: change(table), userEvent: "input" });
      });
      button.append(glyph("plus", 13));
      return button;
    };
    wrap.append(
      scroll,
      add(t("Add column"), "column", addColumn),
      add(t("Add row"), "row", addRow),
    );
    // posAtDOM needs the element in the document, which it is only after this returns.
    fill(view, wrap, this.source, this.host);
    return wrap;
  }
  override updateDOM(dom: HTMLElement, view: EditorView) {
    if (!dom.classList.contains("at-table")) return false;
    fill(view, dom, this.source, this.host);
    return true;
  }
  override ignoreEvent() {
    return true;
  }
}

/** Arrow keys walk from the text into the table next to it. */
export function enterTable(view: EditorView, pos: number, row: "first" | "last") {
  for (const wrap of view.dom.querySelectorAll<HTMLElement>(".at-table")) {
    const table = read(view, wrap);
    if (table && table.from <= pos && table.to >= pos)
      return focusCell(wrap, row === "first" ? 0 : table.rows.length - 1, 0);
  }
  return false;
}

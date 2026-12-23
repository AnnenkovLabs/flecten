// Typing, caret and keyboard behaviour that makes the hidden prefixes feel like blocks.
import { type ChangeSpec, EditorState, type StateCommand } from "@codemirror/state";
import { EditorView, type KeyBinding, keymap } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import {
  around,
  blocks,
  continues,
  inCode,
  linePrefix,
  moveBlock,
  treeOf,
  turnInto,
} from "./editor-blocks";
import { type InlineMark, linkAt, setLink, toggleMark } from "./editor-inline";
import { enterTable } from "./editor-table-view";

/** The caret never rests before or inside a hidden prefix. */
export const clampCaret = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection && !tr.docChanged) return tr;
  const range = tr.newSelection.main;
  if (!range.empty) return tr;
  const end = linePrefix(tr.state, tr.state.doc.lineAt(range.head)).end;
  return range.head < end ? [tr, { selection: { anchor: end }, sequential: true }] : tr;
});

function caret(state: EditorState) {
  const { main } = state.selection;
  if (!main.empty) return;
  const line = state.doc.lineAt(main.head);
  return { head: main.head, line, prefix: linePrefix(state, line) };
}

const left: StateCommand = ({ state, dispatch }) => {
  const at = caret(state);
  if (!at || at.head !== at.prefix.end || at.prefix.end === at.line.from) return false;
  if (at.line.number > 1)
    dispatch(state.update({ selection: { anchor: at.line.from - 1 }, scrollIntoView: true }));
  return true;
};

const backspace = (view: EditorView) => {
  const { state } = view;
  const at = caret(state);
  if (!at || at.head !== at.prefix.end) return false;
  if (at.prefix.end > at.line.from) {
    const changes = state.changes(turnInto(state, at.head, at.head, "text"));
    view.dispatch({
      changes,
      selection: { anchor: changes.mapPos(at.head, 1) },
      userEvent: "delete",
    });
    return true;
  }
  // Deleting the break after a table, or the blank line under it, would turn text into a row.
  const { doc } = state;
  let above = at.line.number - 1;
  if (above > 1 && !doc.line(above).text.trim()) above--;
  if (!above || !around(state, doc.line(above).to, -1).includes("Table")) return false;
  const next = at.line.number < doc.lines ? doc.line(at.line.number + 1).text : "";
  const table = doc.line(above).to;
  if (!at.line.length && !next.trim())
    view.dispatch({ changes: { from: at.line.from - 1, to: at.line.to }, userEvent: "delete" });
  enterTable(view, table, "last");
  return true;
};

const enter: StateCommand = ({ state, dispatch }) => {
  const at = caret(state);
  if (!at || inCode(state, at.head)) return false;
  const { head, line, prefix } = at;
  const content = state.doc.sliceString(prefix.end, line.to).trim();
  const send = (changes: ChangeSpec, anchor: number) =>
    dispatch(
      state.update({ changes, selection: { anchor }, scrollIntoView: true, userEvent: "input" }),
    );
  if (prefix.kind.startsWith("h") && content && head === prefix.end) {
    send({ from: line.from, insert: "\n" }, head + 1);
    return true;
  }
  if (!["bullet", "number", "todo", "quote"].includes(prefix.kind)) return false;
  if (!content) {
    if (prefix.depth > 1) return outdent({ state, dispatch });
    const changes = state.changes(turnInto(state, head, head, "text"));
    send(changes, changes.mapPos(head, 1));
    return true;
  }
  let lead = line.text.slice(0, prefix.end - line.from);
  const mark = prefix.markFrom - line.from;
  if (prefix.kind === "todo") {
    const box = lead.indexOf("[", mark);
    lead = `${lead.slice(0, box + 1)} ${lead.slice(box + 2)}`;
  } else if (prefix.kind === "number") {
    const number = Number.parseInt(lead.slice(mark), 10);
    lead = `${lead.slice(0, mark)}${number + 1}${lead.slice(mark + String(number).length)}`;
  }
  if (head === prefix.end) send({ from: line.from, insert: `${lead}\n` }, head + lead.length + 1);
  else send({ from: head, insert: `\n${lead}` }, head + lead.length + 1);
  return true;
};

/** The list item whose first line holds the caret or the closest one around it. */
function item(state: EditorState) {
  const line = state.doc.lineAt(state.selection.main.head);
  const prefix = linePrefix(state, line);
  if (!prefix.depth) return;
  let node: SyntaxNode | null = treeOf(state).resolveInner(line.from + prefix.indent.length, 1);
  while (node && node.name !== "ListItem") node = node.parent;
  return node ?? undefined;
}
const column = (state: EditorState, node: SyntaxNode) =>
  node.from - state.doc.lineAt(node.from).from;

function shift(state: EditorState, node: SyntaxNode, by: number) {
  const changes: ChangeSpec[] = [];
  const last = state.doc.lineAt(node.to).number;
  for (let i = state.doc.lineAt(node.from).number; i <= last; i++) {
    const line = state.doc.line(i);
    if (by > 0) changes.push({ from: line.from, insert: " ".repeat(by) });
    else {
      let n = 0;
      while (n < -by && line.text[n] === " ") n++;
      if (n) changes.push({ from: line.from, to: line.from + n });
    }
  }
  const set = state.changes(changes);
  return state.update({
    changes: set,
    selection: state.selection.map(set, 1),
    userEvent: "input.indent",
  });
}

const indent: StateCommand = ({ state, dispatch }) => {
  const node = item(state);
  if (!node) return false;
  const above = node.prevSibling;
  const mark = above?.getChild("ListMark");
  // Nesting goes under the content of the item above: its marker and a space.
  if (above?.name === "ListItem" && mark) dispatch(shift(state, node, mark.to - mark.from + 1));
  return true;
};

const outdent: StateCommand = ({ state, dispatch }) => {
  const node = item(state);
  if (!node) return false;
  let parent = node.parent;
  while (parent && parent.name !== "ListItem") parent = parent.parent;
  if (parent) dispatch(shift(state, node, column(state, parent) - column(state, node)));
  return true;
};

const move =
  (by: -1 | 1): StateCommand =>
  ({ state, dispatch }) => {
    const { head } = state.selection.main;
    const list = blocks(state);
    const index = list.findIndex((b) => b.from <= head && b.to >= head);
    const block = list[index];
    if (!block) return true;
    const edit = moveBlock(state, index, by < 0 ? index - 1 : index + 2);
    if (edit)
      dispatch(
        state.update({
          changes: edit.changes,
          selection: { anchor: edit.anchor + head - block.from },
          scrollIntoView: true,
          userEvent: "move",
        }),
      );
    return true;
  };

const format =
  (name: InlineMark): StateCommand =>
  ({ state, dispatch }) => {
    if (state.selection.main.empty) return false;
    dispatch(state.update({ ...toggleMark(state, name), userEvent: "input.format" }));
    return true;
  };

function toTable(view: EditorView, by: -1 | 1) {
  const at = caret(view.state);
  if (!at) return false;
  const number = at.line.number + by;
  if (number < 1 || number > view.state.doc.lines) return false;
  const next = view.state.doc.line(number);
  return enterTable(view, by > 0 ? next.from : next.to, by > 0 ? "first" : "last");
}

export interface KeyHost {
  link: () => void;
  blockMenu: () => void;
}

export function editorKeys(host: KeyHost) {
  const bindings: KeyBinding[] = [
    { key: "Enter", run: enter },
    { key: "Backspace", run: backspace },
    { key: "ArrowLeft", run: left },
    { key: "Mod-ArrowLeft", mac: "Alt-ArrowLeft", run: left },
    { key: "ArrowDown", run: (view) => toTable(view, 1) },
    { key: "ArrowUp", run: (view) => toTable(view, -1) },
    { key: "Tab", run: indent, shift: outdent },
    { key: "Alt-Shift-ArrowUp", run: move(-1) },
    { key: "Alt-Shift-ArrowDown", run: move(1) },
    { key: "Mod-b", run: format("StrongEmphasis") },
    { key: "Mod-i", run: format("Emphasis") },
    { key: "Mod-Shift-x", run: format("Strikethrough") },
    { key: "Mod-e", run: format("InlineCode") },
    {
      key: "Mod-k",
      run: ({ state }) => {
        if (state.selection.main.empty && !linkAt(state)) return false;
        host.link();
        return true;
      },
    },
    {
      key: "Mod-/",
      run: () => {
        host.blockMenu();
        return true;
      },
    },
  ];
  return [keymap.of(bindings), conversions, pasteLink];
}

// Text that starts a block on its own, without the blank line a paragraph would need.
const starters = new Set(["-", "*", "+", ">", "#", "|", "`", "["]);

const conversions = EditorView.inputHandler.of((view, from, to, text) => {
  const { state } = view;
  if (from !== to || inCode(state, from)) return false;
  const line = state.doc.lineAt(from);
  const before = line.text.slice(0, from - line.from);
  const rest = before.trimStart();
  const indentation = before.slice(0, before.length - rest.length);
  const afterText =
    line.number > 1 &&
    !!state.doc.line(line.number - 1).text.trim() &&
    !around(state, line.from - 1, -1).includes("ListItem");
  const put = (start: number, insert: string, anchor = start + insert.length) => {
    view.dispatch({
      changes: { from: start, to, insert },
      selection: { anchor },
      userEvent: "input.type",
    });
    return true;
  };
  if (text === " ") {
    const task = ["[]", "[ ]", "- []", "- [ ]"].includes(rest);
    // Under a paragraph `- ` reads as a heading underline, and `1. ` as more text.
    const gap = afterText && (task || ["-", "*", "+", "1."].includes(rest)) ? "\n" : "";
    if (task) return put(line.from, `${gap}${indentation}- [ ] `);
    if (gap) return put(line.from, `${gap}${before} `);
    return false;
  }
  const alone = from === line.to;
  if (text === "`" && rest === "``" && alone)
    return put(line.from + indentation.length, "```\n\n```", line.from + indentation.length + 4);
  if (text === "-" && before === "--" && alone)
    return put(line.from, `${afterText ? "\n" : ""}---\n`);
  const first = text[0] ?? "";
  if (!line.length && !starters.has(first) && !"0123456789".includes(first))
    if (continues(state, line)) return put(from, `\n${text}`);
  return false;
});

const pasteLink = EditorView.domEventHandlers({
  paste(event, view) {
    const { from, to, empty } = view.state.selection.main;
    const url = event.clipboardData?.getData("text/plain").trim() ?? "";
    if (empty || url.includes(" ") || url.includes("\n") || !URL.canParse(url)) return false;
    if (!["http:", "https:"].includes(new URL(url).protocol)) return false;
    if (view.state.sliceDoc(from, to).includes("\n") || inCode(view.state, from)) return false;
    const change = !linkAt(view.state) && setLink(view.state, url);
    if (!change) return false;
    event.preventDefault();
    view.dispatch({ ...change, userEvent: "input.paste" });
    return true;
  },
});

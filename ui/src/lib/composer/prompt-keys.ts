import { Extension } from "@tiptap/core";
import { baseKeymap, chainCommands, setBlockType, toggleMark } from "@tiptap/pm/commands";
import { gapCursor } from "@tiptap/pm/gapcursor";
import { history, redo, undo } from "@tiptap/pm/history";
import { keymap } from "@tiptap/pm/keymap";
import type { MarkType, NodeType } from "@tiptap/pm/model";
import { liftListItem, sinkListItem, splitListItem } from "@tiptap/pm/schema-list";
import { type Command, type EditorState, Plugin, TextSelection } from "@tiptap/pm/state";
import { goToNextCell, tableEditing } from "@tiptap/pm/tables";
import { addressTags } from "./prompt-links";

const paragraphOf = (state: EditorState) => state.schema.nodes.paragraph as NodeType;
const listItem = (state: EditorState) => state.schema.nodes.listItem as NodeType;

/** Leaves a code block or quote from an empty last line, the way every chat composer does. */
const exitBlock: Command = (state, dispatch) => {
  const { $from, empty } = state.selection;
  if (!empty || $from.parentOffset !== $from.parent.content.size) return false;
  const code = $from.parent.type.spec.code === true;
  const quoted = $from.depth > 1 && $from.node(-1).type.name === "blockquote";
  if (!code && !quoted) return false;
  if (!$from.parent.textContent.endsWith("\n") && !(quoted && !$from.parent.content.size)) {
    return false;
  }
  if (dispatch) {
    const tr = state.tr;
    if ($from.parent.content.size) tr.delete($from.pos - 1, $from.pos);
    const after = tr.mapping.map(code ? $from.after() : $from.after(-1));
    tr.insert(after, paragraphOf(state).create());
    dispatch(tr.setSelection(TextSelection.create(tr.doc, after + 1)).scrollIntoView());
  }
  return true;
};

const nextListItem: Command = (state, dispatch) => {
  const { $from } = state.selection;
  if ($from.depth < 2 || $from.node(-1).type !== listItem(state)) return false;
  if (!$from.parent.content.size && $from.node(-1).childCount === 1) {
    return liftListItem(listItem(state))(state, dispatch);
  }
  return splitListItem(listItem(state), { checked: null })(state, dispatch);
};

const afterHeading: Command = (state, dispatch) => {
  const { $from } = state.selection;
  if ($from.parent.type.name !== "heading") return false;
  if (dispatch) {
    const tr = state.tr.deleteSelection();
    const at = tr.selection.from;
    tr.split(at, 1, [{ type: paragraphOf(state) }]);
    dispatch(tr.scrollIntoView());
  }
  return true;
};

const literalNewline: Command = (state, dispatch) => {
  dispatch?.(state.tr.insertText("\n").scrollIntoView());
  return true;
};

/** A line break, as far as the block under the caret has such a thing. */
export const newline = chainCommands(exitBlock, nextListItem, afterHeading, literalNewline);

const CHIPS = new Set(["mention", "address"]);
const removeChip =
  (direction: -1 | 1): Command =>
  (state, dispatch) => {
    const { selection } = state;
    if (!selection.empty) return false;
    const adjacent = direction === -1 ? selection.$from.nodeBefore : selection.$from.nodeAfter;
    if (!adjacent || !CHIPS.has(adjacent.type.name)) return false;
    const from = selection.from - (direction === -1 ? adjacent.nodeSize : 0);
    dispatch?.(state.tr.delete(from, from + adjacent.nodeSize));
    return true;
  };

/** Backspace at the start of a list item, heading or code block takes the formatting off first. */
const unwrapAtStart: Command = (state, dispatch) => {
  const { $from, empty } = state.selection;
  if (!empty || $from.parentOffset) return false;
  if ($from.depth > 1 && $from.node(-1).type === listItem(state) && !$from.index(-1)) {
    return liftListItem(listItem(state))(state, dispatch);
  }
  const type = $from.parent.type.name;
  if (type === "heading" || (type === "codeBlock" && !$from.parent.content.size)) {
    return setBlockType(paragraphOf(state))(state, dispatch);
  }
  return false;
};

const format =
  (name: "bold" | "italic"): Command =>
  (state, dispatch) => {
    // The key belongs to the composer even where the block takes no marks: nothing else may act on it.
    toggleMark(state.schema.marks[name] as MarkType)(state, dispatch);
    return true;
  };

/** There is always a line to type on below a table or code block. */
const trailingLine = new Plugin({
  appendTransaction(transactions, _old, state) {
    if (!transactions.some((tr) => tr.docChanged)) return null;
    if (state.doc.lastChild?.type.name === "paragraph") return null;
    return state.tr.insert(state.doc.content.size, paragraphOf(state).create());
  },
});

/** Typing inside or next to dictated words is not dictation. */
const typedIsTyped = new Plugin({
  appendTransaction(_transactions, _old, state) {
    const { selection, storedMarks } = state;
    const dictated = state.schema.marks.dictated as MarkType;
    if (!selection.empty) return null;
    const marks = storedMarks ?? selection.$from.marks();
    if (!dictated.isInSet(marks)) return null;
    return state.tr.setStoredMarks(dictated.removeFromSet(marks));
  },
});

export const promptEditing = Extension.create({
  name: "promptEditing",
  addProseMirrorPlugins: () => [
    history(),
    keymap({
      "Mod-z": undo,
      "Mod-Shift-z": redo,
      "Mod-y": redo,
      "Mod-b": format("bold"),
      "Mod-i": format("italic"),
      // The composer sends on Enter before this sees it; other prompt boxes break the line.
      Enter: newline,
      "Shift-Enter": newline,
      "Alt-Enter": newline,
      Backspace: chainCommands(removeChip(-1), unwrapAtStart),
      Delete: removeChip(1),
      // Outside a list or table these fall through, so Tab still moves focus.
      Tab: (state, dispatch) =>
        goToNextCell(1)(state, dispatch) || sinkListItem(listItem(state))(state, dispatch),
      "Shift-Tab": (state, dispatch) =>
        goToNextCell(-1)(state, dispatch) || liftListItem(listItem(state))(state, dispatch),
    }),
    keymap(baseKeymap),
    gapCursor(),
    tableEditing(),
    trailingLine,
    typedIsTyped,
    addressTags,
  ],
});

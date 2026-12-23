// Pure toggling of inline marks (bold, italic, strike, code) and links over a selection.
import type { ChangeSpec, EditorState } from "@codemirror/state";
import type { SyntaxNode } from "@lezer/common";
import { around, linePrefix, treeOf } from "./editor-blocks";

export const inlineMarks = {
  StrongEmphasis: "**",
  Emphasis: "*",
  Strikethrough: "~~",
  InlineCode: "`",
} as const;
export type InlineMark = keyof typeof inlineMarks;

/** The selected text of each line, without block prefixes and surrounding spaces. */
function segments(state: EditorState) {
  const { from, to } = state.selection.main;
  const result: { from: number; to: number }[] = [];
  for (let i = state.doc.lineAt(from).number; i <= state.doc.lineAt(to).number; i++) {
    const line = state.doc.line(i);
    if (around(state, line.from).includes("FencedCode")) continue;
    let start = Math.max(from, linePrefix(state, line).end);
    let end = Math.min(to, line.to);
    while (start < end && !state.doc.sliceString(start, start + 1).trim()) start++;
    while (end > start && !state.doc.sliceString(end - 1, end).trim()) end--;
    if (end > start) result.push({ from: start, to: end });
  }
  return result;
}

function covering(state: EditorState, name: string, from: number, to: number) {
  for (let n: SyntaxNode | null = treeOf(state).resolveInner(from, 1); n; n = n.parent)
    if (n.name === name && n.from <= from && n.to >= to) return n;
  return null;
}
export const linkAt = (state: EditorState) =>
  covering(state, "Link", state.selection.main.from, state.selection.main.to);

export function markActive(state: EditorState, name: InlineMark) {
  const parts = segments(state);
  return parts.length > 0 && parts.every((s) => covering(state, name, s.from, s.to));
}

const unmark = (node: SyntaxNode): ChangeSpec[] => {
  const first = node.firstChild;
  const last = node.lastChild;
  return first && last && first.from !== last.from
    ? [
        { from: first.from, to: first.to },
        { from: last.from, to: last.to },
      ]
    : [];
};

/** Adds the mark to the selection, or removes it when all of the selection already has it. */
export function toggleMark(state: EditorState, name: InlineMark) {
  const mark = inlineMarks[name];
  const changes: ChangeSpec[] = [];
  const active = markActive(state, name);
  const seen = new Set<number>();
  for (const s of segments(state)) {
    const node = covering(state, name, s.from, s.to);
    if (node) {
      if (active && !seen.has(node.from)) changes.push(...unmark(node));
      seen.add(node.from);
      continue;
    }
    treeOf(state).iterate({
      from: s.from,
      to: s.to,
      enter(ref) {
        if (ref.name === name && ref.from >= s.from && ref.to <= s.to)
          changes.push(...unmark(ref.node));
      },
    });
    changes.push({ from: s.from, insert: mark }, { from: s.to, insert: mark });
  }
  const set = state.changes(changes);
  const { from, to } = state.selection.main;
  return { changes: set, selection: { anchor: set.mapPos(from, 1), head: set.mapPos(to, -1) } };
}

/** Wraps the selection as `[text](url)`, or unwraps the link around it when `url` is empty. */
export function setLink(state: EditorState, url: string) {
  const node = linkAt(state);
  const { from, to } = state.selection.main;
  if (node) {
    const marks = node.getChildren("LinkMark");
    const open = marks[0];
    const close = marks[1];
    if (!open || !close) return;
    const set = state.changes([
      { from: open.from, to: open.to },
      { from: close.from, to: node.to },
    ]);
    return { changes: set, selection: { anchor: set.mapPos(from, 1), head: set.mapPos(to, -1) } };
  }
  if (!url || to <= from) return;
  const target = url.includes(" ") || url.includes(")") ? `<${url}>` : url;
  const set = state.changes([
    { from, insert: "[" },
    { from: to, insert: `](${target})` },
  ]);
  return { changes: set, selection: { anchor: from + 1, head: to + 1 } };
}

/** Whether the mark covers the selection, or the caret. */
export function markOn(state: EditorState, name: InlineMark) {
  const { from, empty } = state.selection.main;
  return empty ? !!covering(state, name, from, from) : markActive(state, name);
}

/**
 * The toolbar's toggle. With only a caret it takes the word around it, and with no word there it
 * writes `sample` already marked and selected, so typing replaces it.
 */
export function applyMark(state: EditorState, name: InlineMark, sample: string) {
  const mark = inlineMarks[name];
  const { from, empty } = state.selection.main;
  if (!empty) return toggleMark(state, name);
  const node = covering(state, name, from, from);
  if (node) {
    const set = state.changes(unmark(node));
    return { changes: set, selection: { anchor: set.mapPos(from, 1) } };
  }
  const word = state.wordAt(from);
  if (word) {
    const insert = [
      { from: word.from, insert: mark },
      { from: word.to, insert: mark },
    ];
    const set = state.changes(insert);
    // At the end of the word the caret stays inside the closing mark.
    return { changes: set, selection: { anchor: set.mapPos(from, from === word.to ? -1 : 1) } };
  }
  return {
    changes: state.changes({ from, insert: mark + sample + mark }),
    selection: { anchor: from + mark.length, head: from + mark.length + sample.length },
  };
}

/** The address of the link at the selection. */
export function linkUrl(state: EditorState) {
  const url = linkAt(state)?.getChild("URL");
  return url ? state.sliceDoc(url.from, url.to) : "";
}

/**
 * Gives the link at the selection a new address, links the selection or the word at the caret,
 * and with neither writes the address as its own text.
 */
export function writeLink(state: EditorState, address: string) {
  const url = URL.canParse(address) ? address : `https://${address}`;
  const target = url.includes(" ") || url.includes(")") ? `<${url}>` : url;
  const old = linkAt(state)?.getChild("URL");
  if (old) return { changes: state.changes({ from: old.from, to: old.to, insert: target }) };
  const { from, empty } = state.selection.main;
  if (!empty) return setLink(state, url);
  const word = state.wordAt(from);
  if (word)
    return setLink(state.update({ selection: { anchor: word.from, head: word.to } }).state, url);
  const insert = `[${address}](${target})`;
  return {
    changes: state.changes({ from, insert }),
    selection: { anchor: from + insert.length },
  };
}

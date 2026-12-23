import { isHistoryTransaction } from "@tiptap/pm/history";
import type { MarkType, NodeType } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";
import type { Transform } from "@tiptap/pm/transform";
import { findLinks, linkTag } from "../link-tags/tag";

/** Marks a transaction whose text arrived whole, so an address right before the caret is complete. */
export const PASTED = "flecten.pasted";

interface Range {
  from: number;
  to: number;
}

function holdsSpace(text: string): boolean {
  return [...text].some((char) => !char.trim());
}

/** Turns the addresses written out in the text of a range into tags. */
export function tagAddresses(tr: Transform, range: Range, caret?: number): void {
  const found: (Range & { href: string })[] = [];
  tr.doc.nodesBetween(range.from, range.to, (node, pos, parent) => {
    if (node.type.spec.code) return false;
    if (!node.isText || !node.text || !parent) return true;
    if (node.marks.some((mark) => mark.type.name === "code")) return false;
    const link = node.marks.find((mark) => mark.type.name === "link");
    // A link with words of its own keeps them.
    if (link && link.attrs.href !== node.text) return false;
    const links = link
      ? [{ start: 0, end: node.text.length, href: node.text }]
      : findLinks(node.text);
    for (const { start, end, href } of links) {
      const from = pos + start;
      const to = pos + end;
      // A dot or bracket after the address may still be a part of it, until a space follows.
      const typing =
        caret !== undefined &&
        caret > from &&
        !holdsSpace(node.text.slice(end, Math.max(end, caret - pos)));
      if (to >= range.from && from <= range.to && !typing && linkTag(href))
        found.push({ from, to, href });
    }
    return false;
  });
  const address = tr.doc.type.schema.nodes.address as NodeType;
  const linkType = tr.doc.type.schema.marks.link as MarkType;
  for (const { from, to, href } of found.reverse()) {
    const marks = linkType.removeFromSet(tr.doc.resolve(from + 1).marks());
    tr.replaceWith(from, to, address.create({ href }, null, marks));
  }
}

/** An address becomes a tag once it is finished: pasted, or followed by the next character. */
export const addressTags = new Plugin({
  appendTransaction(transactions, _old, state) {
    // Undoing the tag brings the address back, and it stays.
    if (transactions.some((tr) => isHistoryTransaction(tr))) return null;
    let from = Number.POSITIVE_INFINITY;
    let to = -1;
    for (const { mapping } of transactions) {
      for (const map of mapping.maps) {
        if (to >= 0) {
          from = map.map(from, -1);
          to = map.map(to, 1);
        }
        map.forEach((_oldStart, _oldEnd, start, end) => {
          from = Math.min(from, start);
          to = Math.max(to, end);
        });
      }
    }
    if (to < 0) return null;
    const pasted = transactions.some((tr) => tr.getMeta(PASTED));
    const { tr } = state;
    tagAddresses(tr, { from, to }, pasted ? undefined : state.selection.from);
    if (!tr.docChanged) return null;
    const { $from } = tr.selection;
    const next = $from.nodeAfter?.text?.[0];
    const word = next !== undefined && next.toLowerCase() !== next.toUpperCase();
    // The next word typed must not run into the address.
    if (pasted && $from.nodeBefore?.type.name === "address" && (!$from.nodeAfter || word))
      tr.insertText(" ");
    return tr;
  },
});

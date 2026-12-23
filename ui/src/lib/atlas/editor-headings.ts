// The headings of a page, for its outline.
import type { EditorState } from "@codemirror/state";
import { treeOf } from "./editor-blocks";

export interface Heading {
  from: number;
  level: number;
  text: string;
}

/** The headings of the page as they read, without their Markdown marks. */
export function headings(state: EditorState): Heading[] {
  const result: Heading[] = [];
  for (let node = treeOf(state).topNode.firstChild; node; node = node.nextSibling) {
    if (!node.name.startsWith("ATXHeading")) continue;
    let text = "";
    let at = node.from;
    node.cursor().iterate((child) => {
      const { name, from, to } = child;
      if (name === "WikiLink") {
        text += state.sliceDoc(at, from) + state.sliceDoc(from + 2, to - 2);
      } else if (name.endsWith("Mark") || name === "URL") {
        text += state.sliceDoc(at, from);
      } else return;
      at = to;
      return false;
    });
    text = (text + state.sliceDoc(at, node.to)).trim();
    if (text) result.push({ from: node.from, level: Number(node.name.slice(-1)), text });
  }
  return result;
}

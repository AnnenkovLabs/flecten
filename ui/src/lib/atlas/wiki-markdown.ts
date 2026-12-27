import { parser } from "@lezer/markdown";
import { wikiParts } from "./links";
import { wiki } from "./preview";

const reserved = new Set("\\[]*_`<>&~");
const prefix = "#wiki-";
const markdown = parser.configure(wiki);

// Rewrites [[Title]] as a Markdown link so the shared chat renderer can show it.
export function wikiToLinks(text: string) {
  let result = "";
  let last = 0;
  markdown.parse(text).iterate({
    enter(node) {
      if (node.name !== "WikiLink") return;
      const target = text.slice(node.from + 2, node.to - 2);
      const label = [...(wikiParts(target).label || target)]
        .map((c) => (reserved.has(c) ? `\\${c}` : c))
        .join("");
      result += `${text.slice(last, node.from)}[${label}](<${prefix}${encodeURIComponent(target)}>)`;
      last = node.to;
    },
  });
  return result + text.slice(last);
}

// A node click lands on the canvas, so the link under the pointer is read from its href.
export function wikiTarget(href: string) {
  return href.startsWith(prefix) ? decodeURIComponent(href.slice(prefix.length)) : undefined;
}

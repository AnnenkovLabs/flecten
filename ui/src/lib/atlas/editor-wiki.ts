import type { MarkdownConfig } from "@lezer/markdown";

/** `[[target]]` as a syntax node. Apart from preview.ts so the table renderer can parse cells too. */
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

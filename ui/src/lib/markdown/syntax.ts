/** Where answers differ from GitHub Flavored Markdown as `marked` reads it. */
import { type MarkedExtension, Tokenizer } from "marked";

/** A full-width mark ends a bare address: nobody puts a space before it. */
const FULL_WIDTH =
  /[\u3000-\u3003\u3008-\u3011\u3014-\u301f\uff01\uff08\uff09\uff0c\uff0e\uff1a\uff1b\uff1f“”‘’]/;
const CJK = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}\u3000-\u303f\uff00-\uff60]/u;
const STRONG = /^\*\*(?![\s*])((?:[^*\n]|\*(?!\*))+?)(?<![\s*])\*\*/;
const INLINE_MATH = /^(?:\\\([\s\S]+?\\\)|\$\$[\s\S]+?\$\$)/;
const BLOCK_MATH =
  /^ {0,3}(?:\$\$(?:(?!\n[ \t]*\n)[\s\S])+?\$\$|\\\[(?:(?!\n[ \t]*\n)[\s\S])+?\\\])[ \t]*(?:\n+|$)/;
const FOOTNOTE = /^ {0,3}(\[\^[^\]\n]+\]:[^\n]*)(?:\n+|$)/;

function escapeText(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

export const answerSyntax: MarkedExtension = {
  tokenizer: {
    // One tilde means "about"; only two strike text out.
    del(src) {
      return src.startsWith("~~") ? false : undefined;
    },
    url(src) {
      const end = src.search(FULL_WIDTH);
      return Tokenizer.prototype.url.call(this, end > 0 ? src.slice(0, end) : src);
    },
  },
  extensions: [
    {
      // Formulas are not drawn, but Markdown must not eat their backslashes, `_` and `*`.
      name: "displayMath",
      level: "block",
      start: (src) => /\n {0,3}(?:\$\$|\\\[)/.exec(src)?.index,
      tokenizer(src) {
        const match = BLOCK_MATH.exec(src);
        return match
          ? { type: "code", raw: match[0], lang: "latex", text: match[0].trim() }
          : undefined;
      },
    },
    {
      name: "math",
      level: "inline",
      start: (src) => /\\\(|\$\$/.exec(src)?.index,
      tokenizer(src) {
        const match = INLINE_MATH.exec(src);
        return match ? { type: "math", raw: match[0] } : undefined;
      },
      renderer: ({ raw }) => escapeText(raw),
    },
    {
      // Without footnote support a one-word definition would turn `[^1]` into a link to that word.
      name: "footnote",
      level: "block",
      tokenizer(src) {
        const match = FOOTNOTE.exec(src);
        if (!match) return undefined;
        const text = match[1] ?? "";
        return { type: "paragraph", raw: match[0], text, tokens: this.lexer.inline(text) };
      },
    },
    {
      // CommonMark does not close `**` between a full-width bracket and a Japanese or Chinese letter.
      name: "cjkStrong",
      level: "inline",
      tokenizer(src) {
        const match = STRONG.exec(src);
        if (!match) return undefined;
        const [raw, text = ""] = match;
        const edges = [text.charAt(0), text.charAt(text.length - 1), src.charAt(raw.length)];
        // An odd backtick means the closing stars are inside code.
        if (!edges.some((char) => CJK.test(char)) || text.split("`").length % 2 === 0)
          return undefined;
        return { type: "strong", raw, text, tokens: this.lexer.inlineTokens(text) };
      },
    },
  ],
};

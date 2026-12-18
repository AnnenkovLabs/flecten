import { Lexer } from "marked";
import { defaultTreeAdapter, parseFragment } from "parse5";

/**
 * An empty HTML comment can stand for a silent internal update. Keep Markdown
 * code, literal examples, nonempty comments and surrounding prose intact.
 */
export function answerBody(text: string, streaming = false): string {
  if (!text.trimStart().startsWith("<!--")) return text;
  const tokens = new Lexer({ gfm: true }).lex(text).filter((token) => token.type !== "space");
  if (tokens.length !== 1 || tokens[0]?.type !== "html") return text;
  let invalid = false;
  const { childNodes } = parseFragment(tokens[0].text.trim(), {
    onParseError(error) {
      if (!streaming || error.code !== "eof-in-comment") invalid = true;
    },
  });
  const node = childNodes[0];
  if (invalid || childNodes.length !== 1 || !node || !defaultTreeAdapter.isCommentNode(node)) {
    return text;
  }
  return node.data.trim() ? text : "";
}

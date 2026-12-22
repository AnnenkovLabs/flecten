import { Lexer, type Token } from "marked";

/** The message without Markdown marks, for pushes and plugin channels. */
export function plainText(text: string) {
  let plain = "";
  function walk(tokens: Token[]) {
    for (const token of tokens) {
      switch (token.type) {
        case "codespan":
          plain += token.text;
          break;
        case "code":
          plain += token.text + "\n";
          break;
        case "list":
          walk(token.items);
          break;
        case "br":
          plain += "\n";
          break;
        default: {
          const inner = (token as { tokens?: Token[] }).tokens;
          if (inner) walk(inner);
          else plain += "text" in token ? token.text : token.raw;
          if (["paragraph", "heading", "list_item"].includes(token.type)) plain += "\n";
        }
      }
    }
  }
  walk(Lexer.lex(text));
  return plain.trim();
}

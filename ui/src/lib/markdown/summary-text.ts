import { decodeHtmlEntities } from "../thread-search-text";
import { SummaryHtmlStream, type SummaryToken } from "./summary-tokenizer";

const LINES = new Set(
  "article blockquote caption dd details div dt figcaption figure h1 h2 h3 h4 h5 h6 li p pre section summary tr".split(
    " ",
  ),
);

/** The words a tag shows from its attributes, as `summary-kit.js` writes them out in the card. */
function attributeWords(token: SummaryToken & { kind: "open" }): string {
  const attrs = new Map(token.attrs);
  const classes = (attrs.get("class") ?? "").split(" ");
  if (classes.includes("stat") || classes.includes("bar")) {
    return [attrs.get("data-label"), attrs.get("data-value")].filter(Boolean).join(" ");
  }
  return attrs.get("data-tab") ?? "";
}

/** A card as plain text, for the clipboard. */
export function summaryText(html: string): string {
  const stream = new SummaryHtmlStream();
  let out = "";
  let pre = 0;
  for (const token of [...stream.push(html), ...stream.finish()]) {
    if (token.kind === "text") {
      // Styles and scripts are not something the person reads.
      if (!token.raw) out += pre ? token.value : token.value.replace(/\s+/g, " ");
      continue;
    }
    const name = token.name.toLowerCase();
    if (token.kind === "open") {
      if (name === "pre") pre += 1;
      if (name === "br") out += "\n";
      const words = attributeWords(token);
      if (words) out += `${words}\n`;
      continue;
    }
    if (name === "pre") pre = Math.max(0, pre - 1);
    if (name === "td" || name === "th") out += "\t";
    else if (LINES.has(name)) out += "\n";
  }
  return decodeHtmlEntities(out)
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n +/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

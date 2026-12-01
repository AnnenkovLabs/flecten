const UNICODE_REPLACEMENTS: ReadonlyMap<string, string> = new Map([
  ["\u2018", "'"],
  ["\u2019", "'"],
  ["\u201A", "'"],
  ["\u201B", "'"],
  ["\u201C", '"'],
  ["\u201D", '"'],
  ["\u201E", '"'],
  ["\u201F", '"'],
  ["\u2010", "-"],
  ["\u2011", "-"],
  ["\u2012", "-"],
  ["\u2013", "-"],
  ["\u2014", "-"],
  ["\u2212", "-"],
  ["\u00A0", " "],
  ["\u2007", " "],
  ["\u202F", " "],
]);

/** Maps common typographic quotes, dashes and non-breaking spaces to plain ASCII. */
export function normalizeUnicodePunctuation(text: string): string {
  let out = "";
  let changed = false;
  for (let index = 0; index < text.length; index += 1) {
    const ch = text[index] ?? "";
    const mapped = UNICODE_REPLACEMENTS.get(ch);
    if (mapped !== undefined) {
      if (!changed) {
        out = text.slice(0, index);
        changed = true;
      }
      out += mapped;
    } else if (changed) {
      out += ch;
    }
  }
  return changed ? out : text;
}

/** Splits a line into its leading indentation whitespace and remaining text. */
export function splitIndent(line: string): { indent: string; rest: string } {
  let index = 0;
  while (index < line.length) {
    const ch = line[index];
    if (ch !== " " && ch !== "\t") break;
    index += 1;
  }
  return { indent: line.slice(0, index), rest: line.slice(index) };
}

import { highlightTree, tagHighlighter, tags } from "@lezer/highlight";
import { parser } from "@lezer/javascript";
import { CODE as COLOURS } from "../../surface";

const highlighter = tagHighlighter([
  { tag: [tags.keyword, tags.self, tags.null, tags.bool], class: COLOURS.keyword },
  { tag: [tags.string, tags.special(tags.string), tags.regexp], class: COLOURS.string },
  { tag: tags.number, class: COLOURS.number },
  { tag: [tags.comment, tags.lineComment, tags.blockComment], class: COLOURS.comment },
  {
    tag: [
      tags.function(tags.variableName),
      tags.function(tags.propertyName),
      tags.typeName,
      tags.className,
    ],
    class: COLOURS.name,
  },
]);

/** Languages the JavaScript grammar reads; anything else is shown in plain ink. */
const DIALECTS: Record<string, string> = {
  ts: "ts",
  typescript: "ts",
  tsx: "ts jsx",
  js: "",
  javascript: "",
  jsx: "jsx",
  json: "",
};

/** A colour, or nothing for plain ink, for every character of every line. */
export function colours(lines: string[], language: string): (string | undefined)[][] {
  const out = lines.map((line) => new Array<string | undefined>(line.length));
  const dialect = DIALECTS[language.toLowerCase()];
  if (dialect === undefined) return out;
  const source = lines.join("\n");
  const tree = parser.configure({ dialect }).parse(source);
  const starts: number[] = [];
  lines.reduce((at, line) => (starts.push(at), at + line.length + 1), 0);
  highlightTree(tree, highlighter, (from, to, colour) => {
    for (let i = 0; i < lines.length; i++) {
      for (
        let at = Math.max(from, starts[i]!);
        at < Math.min(to, starts[i]! + lines[i]!.length);
        at++
      )
        out[i]![at - starts[i]!] = colour;
    }
  });
  return out;
}

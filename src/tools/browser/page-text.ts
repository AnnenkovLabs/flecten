import type { CallReply } from "../../browser/calls";

/** The text of a page for `browser_read` and for opening in browse mode. */

const PART = 12_000;

function wholeText(texts: NonNullable<CallReply["texts"]>): string {
  return texts
    .map(({ url, text }, index) => (index > 0 ? `### Frame: ${url}\n\n${text}` : text))
    .join("\n\n");
}

/** The lines that hold the words with a line around them, under the heading they stand in. */
function matching(text: string, find: string): string {
  const wanted = find.toLowerCase();
  const lines = text.split("\n").filter((line) => line.trim());
  const heading = (line: string | undefined) => line?.startsWith("#") === true;
  const keep = new Set<number>();
  let last = -1;
  lines.forEach((line, index) => {
    if (heading(line)) last = index;
    if (!line.toLowerCase().includes(wanted)) return;
    if (last >= 0) keep.add(last);
    if (index > 0) keep.add(index - 1);
    keep.add(index);
    if (index + 1 < lines.length && !heading(lines[index + 1])) keep.add(index + 1);
  });
  return [...keep]
    .sort((a, b) => a - b)
    .map((at, index, all) => (index && all[index - 1] !== at - 1 ? "\n" : "") + lines[at])
    .join("\n");
}

export function pageText(
  reply: CallReply,
  options: { find?: string | undefined; from?: number | undefined; part?: number } = {},
): string {
  const texts = reply.texts ?? [];
  let text = wholeText(texts);
  if (!text) return "The page has no text yet. browser_look shows its controls.";
  if (options.find) {
    text = matching(text, options.find);
    if (!text)
      return `No text on the page matches "${options.find}". Try another word or call browser_read without find.`;
  }
  const from = options.from ?? 0;
  const part = text.slice(from, from + (options.part ?? PART));
  const end = from + part.length;
  const notes = [
    ...(end < text.length
      ? [`${text.length - end} more characters. Call browser_read with from: ${end}.`]
      : []),
    ...(from === 0 && texts[0]?.partial
      ? ["This is the main part of the page. `find` also searches around it."]
      : []),
  ];
  return [part || "Nothing from there on.", ...notes].join("\n\n");
}

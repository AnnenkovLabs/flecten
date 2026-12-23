// A plan as Markdown: its title, its headings and edits of one section.
import type { Nodes } from "mdast";
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmFromMarkdown } from "mdast-util-gfm";
import { gfm } from "micromark-extension-gfm";

interface Heading {
  depth: number;
  text: string;
  start: number;
  end: number;
}

const textOf = (node: Nodes): string =>
  "value" in node ? node.value : "children" in node ? node.children.map(textOf).join("") : "";

/** Headings at the top level of the document; one inside a list or a quote opens no section. */
function headings(markdown: string): Heading[] {
  const tree = fromMarkdown(markdown, {
    extensions: [gfm()],
    mdastExtensions: [gfmFromMarkdown()],
  });
  return tree.children.flatMap((node) =>
    node.type === "heading"
      ? [
          {
            depth: node.depth,
            text: textOf(node).trim(),
            start: node.position?.start.offset ?? 0,
            end: node.position?.end.offset ?? 0,
          },
        ]
      : [],
  );
}

/** A leading level 1 heading is the title of the plan. */
export function splitTitle(markdown: string): { title?: string; body: string } {
  const source = markdown.trim();
  const first = headings(source)[0];
  if (first?.depth !== 1 || first.start !== 0) return { body: source };
  return { title: first.text, body: source.slice(first.end).trim() };
}

export const joinTitle = (title: string | undefined, body: string): string =>
  title ? `# ${title}\n\n${body}`.trimEnd() : body;

/**
 * Replaces the section under the heading `section` up to the next heading of the same or a
 * higher level, adds it at the end when there is none, and removes it when `text` is empty.
 */
export function editSection(body: string, section: string, text: string): string {
  // "## Steps" and "Steps" name the same section.
  const name = headings(section.trim())[0]?.text ?? section.trim();
  const all = headings(body);
  const index = all.findIndex((heading) => heading.text === name);
  const found = all[index];
  const next = found && all.slice(index + 1).find((heading) => heading.depth <= found.depth);
  const start = found?.start ?? body.length;
  const end = found ? (next?.start ?? body.length) : body.length;
  const depth = found?.depth ?? Math.min(2, ...all.map((heading) => heading.depth));
  let replacement = text.trim();
  const own = headings(replacement)[0];
  // Text that opens with a heading of this level brings its own, which may rename the section.
  if (replacement && !(own?.start === 0 && (own.text === name || own.depth <= depth))) {
    const line = found ? body.slice(found.start, found.end) : `${"#".repeat(depth)} ${name}`;
    replacement = `${line}\n\n${replacement}`;
  }
  return [body.slice(0, start).trim(), replacement, body.slice(end).trim()]
    .filter(Boolean)
    .join("\n\n");
}

export function outline(body: string): string {
  const all = headings(body);
  const top = Math.min(...all.map((heading) => heading.depth));
  return all.map((heading) => `${"  ".repeat(heading.depth - top)}- ${heading.text}`).join("\n");
}

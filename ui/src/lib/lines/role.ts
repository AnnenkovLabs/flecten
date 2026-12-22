import type { MentionSpan } from "../composer/prompt-document";

/** A role is stored as plain text; `@<project path>` of a known project shows as a chip. */
export function mentionSpans(
  text: string,
  projects: readonly { path: string; name: string }[],
): MentionSpan[] {
  const longest = projects.toSorted((a, b) => b.path.length - a.path.length);
  const spans: MentionSpan[] = [];
  for (let at = text.indexOf("@"); at >= 0; at = text.indexOf("@", at + 1)) {
    const project = longest.find(({ path }) => text.startsWith(path, at + 1));
    if (!project) continue;
    const { path, name } = project;
    const end = at + 1 + path.length;
    spans.push({ start: at, end, path, kind: "folder", label: name });
    at = end - 1;
  }
  return spans;
}

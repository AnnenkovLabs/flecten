import type { MentionSpan } from "./prompt-document";

export function findMentionTrigger(
  text: string,
  caret: number,
  mentions: readonly MentionSpan[],
): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const at = before.lastIndexOf("@");
  if (at < 0 || mentions.some((mention) => mention.start <= at && at < mention.end)) return null;
  const previous = at === 0 ? " " : before.charAt(at - 1);
  if (previous !== " " && previous !== "\n" && previous !== "\t") return null;
  const query = before.slice(at + 1);
  if (query.includes(" ") || query.includes("\n") || query.includes("\t")) return null;
  return { start: at, query };
}

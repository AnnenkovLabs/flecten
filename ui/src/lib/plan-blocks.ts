// A plan cut into the passages that can be commented on and marked as changed.
import { marked, type Token } from "marked";

export interface PlanBlock {
  raw: string;
  /** Heading of the section the passage is in. */
  section: string;
  /** Set when the passage is a heading itself. */
  depth?: number;
  /** First and last line of the passage, counted from 1. */
  from: number;
  to: number;
}

/** What a card shows: the reviewed version, the waiting one, or what an old call carried. */
export function shownPlan(
  input: { title?: unknown; plan?: unknown } | undefined,
  result: { title?: string | undefined; text?: string | undefined } | undefined,
  waiting: { title: string; text: string } | undefined,
): { title: string; text: string } {
  const old = (value: unknown) => (typeof value === "string" ? value : "");
  return {
    title: result?.title ?? waiting?.title ?? old(input?.title),
    text: result?.text ?? waiting?.text ?? old(input?.plan),
  };
}

const plain = (tokens: readonly Token[]): string =>
  tokens
    .map((token) =>
      "tokens" in token && token.tokens ? plain(token.tokens) : "text" in token ? token.text : "",
    )
    .join("");

export function planBlocks(text: string): PlanBlock[] {
  const source = text.replaceAll("\r\n", "\n");
  const blocks: PlanBlock[] = [];
  let section = "";
  let cursor = 0;
  let line = 1;
  const lines = (end: number) => source.slice(cursor, end).split("\n").length - 1;
  for (const token of marked.lexer(source)) {
    if (token.type === "space") continue;
    // A list is cut into its items, so one step can be commented on by itself.
    const parts: string[] =
      token.type === "list" ? token.items.map((item: { raw: string }) => item.raw) : [token.raw];
    for (const part of parts) {
      const raw = part.trimEnd();
      const at = Math.max(source.indexOf(raw, cursor), cursor);
      line += lines(at);
      cursor = at;
      if (token.type === "heading") section = plain(token.tokens ?? []);
      const to = line + raw.split("\n").length - 1;
      blocks.push({
        raw,
        section,
        from: line,
        to,
        ...(token.type === "heading" ? { depth: token.depth } : {}),
      });
    }
  }
  return blocks;
}

/** Headings of the highest level the plan uses: its sections. */
export function sections(blocks: readonly PlanBlock[]): { name: string; block: number }[] {
  const top = Math.min(...blocks.map((block) => block.depth ?? Number.POSITIVE_INFINITY));
  return blocks.flatMap((block, index) =>
    block.depth === top ? [{ name: block.section, block: index }] : [],
  );
}

/** Where a comment belongs: its passage, else one that holds the quote, else its section. */
export function blockOf(
  blocks: readonly PlanBlock[],
  comment: { block?: string; quote: string; section: string },
): number {
  const inSection = (block: PlanBlock) => block.section === comment.section;
  const found = [
    blocks.findIndex((block) => block.raw === comment.block && inSection(block)),
    comment.quote
      ? blocks.findIndex((block) => inSection(block) && block.raw.includes(comment.quote))
      : -1,
    blocks.findIndex(inSection),
  ].find((index) => index >= 0);
  return found ?? blocks.length - 1;
}

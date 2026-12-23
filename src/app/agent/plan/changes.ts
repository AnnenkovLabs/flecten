// What differs between two versions of a plan, for the model and for the review.
import { diffText } from "../../../tools/util/diff";

const MARK = { add: "+", del: "-", ctx: " " } as const;

/** Unified diff, so the agent reads exactly what the user changed. */
export function planDiff(before: string, after: string): string {
  const lines = diffText(before, after).hunks.flatMap((hunk) => [
    hunk.header,
    ...hunk.lines.map((line) => `${MARK[line.kind]}${line.text}`),
  ]);
  return ["```diff", ...lines, "```"].join("\n");
}

/** Lines of `after` that are new, and the line that follows each removal. */
export function changedLines(before: string, after: string): number[] {
  const changed = new Set<number>();
  for (const hunk of diffText(before, after).hunks) {
    let last = hunk.lines.find((line) => line.newLine !== null)?.newLine ?? 1;
    for (const line of hunk.lines) {
      if (line.newLine !== null) last = line.newLine;
      if (line.kind === "add") changed.add(last);
      if (line.kind === "del") changed.add(line === hunk.lines[0] ? last : last + 1);
    }
  }
  return [...changed];
}

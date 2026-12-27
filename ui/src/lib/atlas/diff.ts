import type { AtlasProposal } from "../../../../shared/atlas";
import type { DiffFile, DiffLine } from "../types";
import { splitPage } from "./frontmatter";

export function proposalDiff(proposal: Pick<AtlasProposal, "base" | "text" | "path">): DiffFile {
  const before = proposal.base.split("\n"),
    after = proposal.text.split("\n");
  const lines: DiffLine[] = [];
  let i = 0,
    j = 0,
    add = 0,
    del = 0;
  while (i < before.length || j < after.length) {
    if (before[i] === after[j]) {
      lines.push({ kind: "ctx", text: before[i] ?? "", oldLine: ++i, newLine: ++j });
      continue;
    }
    const old = before[i],
      next = after[j];
    const removed = next === undefined ? -1 : before.indexOf(next, i);
    const inserted = old === undefined ? -1 : after.indexOf(old, j);
    if (
      next === undefined ||
      (old !== undefined && (inserted < 0 || (removed >= 0 && removed - i <= inserted - j)))
    ) {
      lines.push({ kind: "del", text: old ?? "", oldLine: ++i, newLine: null });
      del++;
    } else {
      lines.push({ kind: "add", text: next, oldLine: null, newLine: ++j });
      add++;
    }
  }
  let start = 0,
    end = lines.length;
  while (lines[start]?.kind === "ctx") start++;
  while (end > start && lines[end - 1]?.kind === "ctx") end--;
  // Properties are shown as context only when the suggestion changes them.
  const header = splitPage(proposal.base).header.split("\n").length - 1;
  start = Math.max(start >= header ? header : 0, start - 3);
  end = Math.min(lines.length, end + 3);
  const visible = lines.slice(start, end);
  const range = `@@ -${start + 1},${visible.length - add} +${start + 1},${visible.length - del} @@`;
  return {
    path: proposal.path,
    kind: "md",
    state: "M",
    add,
    del,
    hunks: [{ header: range, lines: visible }],
  };
}

import type { Materials } from "../contracts";
import type { FileChange } from "./changes";
import { baseName } from "./labels";

/** Everything real one request produced that the table may show. */
export interface Work {
  pictures: Map<string, { url: string; about: string }>;
  changes: Map<string, FileChange>;
}

export const createWork = (): Work => ({ pictures: new Map(), changes: new Map() });

const turns = new Map<string, Work>();
const KEPT = 20;
const LIMIT = 6000;

export function rememberTurn(turn: string, work: Work): void {
  turns.set(turn, work);
  if (turns.size > KEPT) turns.delete(turns.keys().next().value!);
}

/** A short stable name for a new picture: its file name if that is free, else picture-N. */
export function addPicture(work: Work, url: string, name: string | undefined, about: string): void {
  if ([...work.pictures.values()].some((one) => one.url === url)) return;
  const file = name === undefined ? "" : baseName(name);
  const short =
    file.length > 0 && file.length <= 32 && !work.pictures.has(file)
      ? file
      : `picture-${work.pictures.size + 1}`;
  work.pictures.set(short, { url, about });
}

function side(change: FileChange, drop: "add" | "del"): string {
  return change.hunks
    .map((hunk) =>
      hunk.lines
        .filter((line) => line.kind !== drop)
        .map((line) => line.text)
        .join("\n"),
    )
    .join("\n...\n");
}

/** Markdown for the scene author: picture names and the real lines before and after. */
export function describeWork(work: Work): string {
  const parts: string[] = [];
  if (work.pictures.size)
    parts.push(
      ["## Pictures", ...[...work.pictures].map(([name, one]) => `- ${name}: ${one.about}`)].join(
        "\n",
      ),
    );
  let room = LIMIT - parts.join("\n\n").length;
  const files = [...work.changes.values()].sort((a, b) => b.add + b.del - (a.add + a.del));
  for (const change of files) {
    const block = `## ${baseName(change.path)}\n\nBefore:\n\`\`\`\n${side(change, "add")}\n\`\`\`\n\nAfter:\n\`\`\`\n${side(change, "del")}\n\`\`\``;
    // Whole files only: a block cut in the middle would misquote the change.
    if (block.length + 2 > room) continue;
    parts.push(block);
    room -= block.length + 2;
  }
  return parts.join("\n\n");
}

export function collectMaterials(turn: string): { materials: Materials; description: string } {
  const work = turns.get(turn) ?? createWork();
  return {
    materials: {
      pictures: Object.fromEntries([...work.pictures].map(([name, one]) => [name, one.url])),
    },
    description: describeWork(work),
  };
}

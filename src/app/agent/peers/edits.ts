import { join } from "node:path";
import { mustGit } from "../../../git/exec";
import { SandboxManager } from "../../../sandbox/manager";
import { CheckpointStore } from "../../../store/checkpoints";
import { hashBytes } from "../../../store/checkpoints/fs";
import { ObjectStore } from "../../../store/checkpoints/objects";
import type { Checkpoint, CheckpointFile } from "../../../store/checkpoints/types";
import { diffText } from "../../../tools/util/diff";
import { redact } from "../../../util/redact";

/** One recorded change of one file. */
export interface Edit {
  checkpoint: Checkpoint;
  file: CheckpointFile;
  objects: ObjectStore;
  /** Set when the change sits in a chat's worktree. */
  branch?: string | undefined;
}

const HEX_ZERO = "0".repeat(40);

/** Recorded changes of the project and of every worktree to the paths `matches` takes, newest first. */
export async function recordedEdits(
  project: string,
  matches: (path: string) => boolean,
): Promise<Edit[]> {
  const sandboxes = await new SandboxManager({ project }).list().catch(() => []);
  const folders = [
    { cwd: project, branch: undefined as string | undefined },
    ...sandboxes.map((record) => ({ cwd: record.path, branch: record.branch })),
  ];
  const found = await Promise.all(
    folders.map(async ({ cwd, branch }) => {
      const store = new CheckpointStore({ cwd });
      const objects = new ObjectStore(join(store.root, "objects"));
      return (await store.list()).flatMap((checkpoint) =>
        checkpoint.files
          .filter(
            (file) =>
              matches(file.path) && (!checkpoint.finalizedAt || file.beforeHash !== file.afterHash),
          )
          .map((file): Edit => ({ checkpoint, file, objects, branch })),
      );
    }),
  );
  return found.flat().sort((a, b) => b.checkpoint.createdAt.localeCompare(a.checkpoint.createdAt));
}

const started = ({ checkpoint }: Edit) => checkpoint.startedAt ?? checkpoint.createdAt;

/** Changes of other chats to the same file while the command behind `edit` ran. */
export function overlapping(edit: Edit, all: readonly Edit[], chatOf: (edit: Edit) => string) {
  if (!edit.checkpoint.startedAt) return [];
  return all.filter(
    (other) =>
      other.file.path === edit.file.path &&
      other.branch === edit.branch &&
      chatOf(other) !== chatOf(edit) &&
      started(other) <= edit.checkpoint.createdAt &&
      other.checkpoint.createdAt >= started(edit),
  );
}

async function content(edit: Edit, hash: string | undefined): Promise<string | undefined> {
  if (!hash) return "";
  const bytes = await edit.objects.read(hash);
  return bytes.includes(0) ? undefined : bytes.toString("utf8");
}

/** The redacted line diff of a change; undefined for binary, unfinished or pruned content. */
export async function changeOf(edit: Edit) {
  if (!edit.checkpoint.finalizedAt) return undefined;
  try {
    const [before, after] = await Promise.all([
      content(edit, edit.file.beforeHash),
      content(edit, edit.file.afterHash),
    ]);
    if (before === undefined || after === undefined) return undefined;
    return diffText(redact(before), redact(after));
  } catch {
    return undefined;
  }
}

export interface Attributed {
  /** Current line numbers each change wrote. */
  owned: Map<Edit, number[]>;
  rest: number[];
  /** Why `rest` has no owner. */
  reason?: "differs" | "older" | "large";
}

/** Walks the recorded contents of one file backwards from what it holds now. */
export async function attributeLines(
  current: Buffer,
  lines: readonly number[],
  edits: readonly Edit[],
): Promise<Attributed> {
  const owned = new Map<Edit, number[]>();
  const used = new Set<Edit>();
  /** Current line number to its number in `text`. */
  let open = new Map(lines.map((line) => [line, line]));
  let text = current.toString("utf8");
  let hash = hashBytes(current);
  let before: string | undefined;
  while (open.size) {
    const candidates = edits.filter(
      (edit) =>
        !used.has(edit) &&
        edit.checkpoint.finalizedAt &&
        edit.file.afterHash === hash &&
        (!before || edit.checkpoint.createdAt <= before),
    );
    let edit = candidates.find((entry) => !entry.branch) ?? candidates[0];
    const from = edit?.checkpoint.startedAt;
    // A command's snapshot also holds what a tool wrote meanwhile; the tool knows its own words.
    if (edit && from)
      edit =
        candidates.find(
          (entry) =>
            !entry.checkpoint.command &&
            entry.checkpoint.createdAt >= from &&
            entry.checkpoint.createdAt <= (edit as Edit).checkpoint.createdAt,
        ) ?? edit;
    if (!edit) return { owned, rest: [...open.keys()], reason: used.size ? "older" : "differs" };
    used.add(edit);
    const previous = await content(edit, edit.file.beforeHash).catch(() => undefined);
    if (previous === undefined) return { owned, rest: [...open.keys()], reason: "older" };
    const diff = diffText(previous, text);
    if (!diff.hunks.length && diff.add + diff.del > 0)
      return { owned, rest: [...open.keys()], reason: "large" };
    const next = new Map<number, number>();
    for (const [line, at] of open) {
      const old = edit.file.beforeHash ? lineBefore(diff.hunks, at) : undefined;
      if (old === undefined) owned.set(edit, [...(owned.get(edit) ?? []), line]);
      else next.set(line, old);
    }
    open = next;
    text = previous;
    hash = edit.file.beforeHash ?? "";
    before = edit.checkpoint.createdAt;
  }
  return { owned, rest: [] };
}

/** Where line `at` of the new text was before; undefined when the change wrote it. */
function lineBefore(hunks: ReturnType<typeof diffText>["hunks"], at: number): number | undefined {
  let shift = 0;
  for (const hunk of hunks) {
    const here = hunk.lines.find((line) => line.newLine === at);
    if (here) return here.oldLine ?? undefined;
    if (hunk.lines.every((line) => line.newLine === null || line.newLine < at))
      shift +=
        hunk.lines.filter((line) => line.kind === "del").length -
        hunk.lines.filter((line) => line.kind === "add").length;
  }
  return at + shift;
}

const COMMIT = "%h by %an, %ad: %s";

export async function lastCommits(cwd: string, path: string): Promise<string[]> {
  const output = await mustGit(cwd, [
    "log",
    "-n",
    "3",
    `--format=${COMMIT}`,
    "--date=iso-strict",
    "--",
    path,
  ]).catch(() => "");
  return output.split("\n").filter(Boolean).map(redact);
}

/** The commits `git blame` names for these lines; uncommitted lines have none. */
export async function commitsOf(
  cwd: string,
  path: string,
  lines: readonly number[],
): Promise<string[]> {
  const ranges = lines.flatMap((line) => ["-L", `${line},${line}`]);
  const output = await mustGit(cwd, ["blame", "--line-porcelain", ...ranges, "--", path]).catch(
    () => "",
  );
  const commits = new Set<string>();
  let header = true;
  for (const line of output.split("\n")) {
    if (header && line) commits.add(line.split(" ")[0] ?? "");
    header = line.startsWith("\t");
  }
  commits.delete(HEX_ZERO);
  commits.delete("");
  if (!commits.size) return [];
  const log = await mustGit(cwd, [
    "log",
    "--no-walk",
    `--format=${COMMIT}`,
    "--date=iso-strict",
    ...commits,
  ]).catch(() => "");
  return log.split("\n").filter(Boolean).map(redact);
}

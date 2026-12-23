import { existsSync } from "node:fs";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import { mustGit as sandboxGit } from "../sandbox/git";
import { listCheckouts, removeWorktree } from "../sandbox/worktree";
import { MoveError } from "./error";
import { bare } from "./folder";
import { type Folder, findRepo, openFolder, present, rootCommit, snapshot } from "./folder-state";
import { mustGit, nul, QUIET_CONFIG, tryGit, withEnv } from "./git";
import { beforeSnapshot, code, commitOf, type Journal, type LandContext, type Plan } from "./place";

/** Writes the files, then the branch, then the staging area. A refused merge changes nothing. */
export async function apply(ctx: LandContext, planned: Plan): Promise<void> {
  const { journal } = planned;
  if (!planned.files || !journal.work) return;
  let { folder, before } = planned.files;
  const { index, tip } = code(ctx);
  if (journal.place === "sandbox") {
    const record = await ctx.sandboxes.create({
      owner: { kind: "chat", label: ctx.manifest.title.slice(0, 200), sessionId: ctx.sessionId },
      base: tip,
      id: journal.sandbox as string,
      branch: journal.branch as string,
      keepBranch: true,
      config: [
        ...QUIET_CONFIG,
        "-c",
        "filter.lfs.process=",
        "-c",
        "filter.lfs.smudge=cat",
        "-c",
        "filter.lfs.required=false",
      ],
    });
    folder = await findRepo(record.path, ctx.signal);
    if (!folder) throw new MoveError("failed", "The separate working copy could not be opened.");
    journal.folder = record.path;
    before = await beforeSnapshot(folder, ctx);
  }
  if (!folder || !before) return;
  const merge = withEnv(folder.git, { GIT_INDEX_FILE: before.indexFile });
  await mustGit(merge, ["read-tree", "-m", "-u", before.work, journal.work]);
  // A sparse checkout writes nothing outside its patterns: what is not staged has no other home.
  const unstaged = await mustGit(folder.git, [
    ...["diff-tree", "-r", "-z", "--name-only", "--no-renames", "--diff-filter=d"],
    ...[index, journal.work],
  ]);
  const unwritten = nul(unstaged).filter((path) => !existsSync(join(folder.top, path)));
  if (unwritten.length)
    await mustGit(
      merge,
      ["checkout-index", "--ignore-skip-worktree-bits", "-f", "-z", "--stdin"],
      `${unwritten.join("\0")}\0`,
    );
  // No `head` in a folder that was already there: its Git state stays as it is.
  if (!folder.own || (journal.place !== "sandbox" && !journal.head)) return;
  if (journal.branch) {
    await mustGit(folder.git, ["update-ref", `refs/heads/${journal.branch}`, tip]);
    await mustGit(folder.git, ["symbolic-ref", "HEAD", `refs/heads/${journal.branch}`]);
  } else if (tip !== (await rootCommit(folder)))
    await mustGit(folder.git, ["update-ref", "--no-deref", "HEAD", tip]);
  // `-i`: files with unstaged changes are what is meant to differ from the staging area.
  await mustGit(folder.git, ["read-tree", "-m", "-i", index]);
  await tryGit(folder.git, ["update-index", "-q", "--refresh"]);
}

async function restoreBranch(folder: Folder, journal: Journal): Promise<void> {
  if (!journal.branch || !journal.tip) return;
  const ref = `refs/heads/${journal.branch}`;
  // Somebody else moved it since: it is no longer ours to put back.
  if ((await commitOf(folder, ref)) !== journal.tip) return;
  if (journal.branchBefore)
    await mustGit(folder.git, ["update-ref", ref, journal.branchBefore, journal.tip]);
  else await mustGit(folder.git, ["update-ref", "-d", ref, journal.tip]);
}

/** Takes back a land that did not reach the chat: cut off by a crash or refused on the way. */
export async function undo(ctx: LandContext, journal: Journal): Promise<void> {
  if (journal.place === "sandbox") {
    const repo = await findRepo(ctx.cwd, ctx.signal);
    if (!repo || !journal.sandbox) return;
    const records = await ctx.sandboxes.list();
    if (records.some((record) => record.id === journal.sandbox))
      await ctx.sandboxes.remove(journal.sandbox, { force: true });
    else {
      // The crash came between the checkout and its record.
      for (const checkout of await listCheckouts(repo)) {
        if (!checkout.path.endsWith(journal.sandbox)) continue;
        const commonDir = await sandboxGit(repo.top, [
          "rev-parse",
          "--path-format=absolute",
          "--git-common-dir",
        ]);
        await removeWorktree(
          { top: repo.top, commonDir: commonDir.trim() },
          { path: checkout.path, branch: journal.branch ?? "", base: "" },
          true,
        );
      }
    }
    await restoreBranch(repo, journal);
    return;
  }
  if (!journal.work || !journal.before || !existsSync(journal.folder)) return;
  const folder = await openFolder(journal.folder, ctx.scratch, ctx.signal);
  const known = await tryGit(folder.git, ["cat-file", "-e", `${journal.work}^{tree}`]);
  const kept = await tryGit(folder.git, ["cat-file", "-e", `${journal.before}^{tree}`]);
  if (known.ok && kept.ok) {
    const plain = await snapshot(folder, join(ctx.scratch, "plain"));
    const extras = await present(folder, plain.work, journal.work);
    const current = await snapshot(folder, join(ctx.scratch, "undo"), extras);
    const changed = async (from: string, to: string) =>
      nul(await mustGit(folder.git, ["diff-tree", "-r", "-z", "--name-only", from, to]));
    const written = new Set(await changed(journal.before, current.work));
    // Every path holds either what was there or what was coming; otherwise a person was here.
    if (!(await changed(current.work, journal.work)).some((path) => written.has(path))) {
      const merge = withEnv(folder.git, { GIT_INDEX_FILE: current.indexFile });
      await mustGit(merge, ["read-tree", "-m", "-u", current.work, journal.before]);
    }
  }
  if (journal.made && (await bare(journal.folder))) {
    await rm(journal.folder, { recursive: true, force: true });
    return;
  }
  if (!folder.own || !journal.head) return;
  await restoreBranch(folder, journal);
  if (journal.head.ref) await mustGit(folder.git, ["symbolic-ref", "HEAD", journal.head.ref]);
  else if (journal.head.commit)
    await mustGit(folder.git, ["update-ref", "--no-deref", "HEAD", journal.head.commit]);
  if (journal.indexBefore)
    await mustGit(folder.git, ["read-tree", "-m", "-i", journal.indexBefore]);
  await tryGit(folder.git, ["update-index", "-q", "--refresh"]);
}

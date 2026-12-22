import conflictTask from "../../../prompts/lines/github-conflict-task.md" with { type: "text" };
import { locateRepo } from "../../sandbox/git";
import type { SandboxRecord } from "../../sandbox/registry";
import type { Line } from "../line";
import { render } from "../memory";
import { botIdentity, type GitOut, Scratch } from "./git";
import type { GitHub } from "./github";
import type { Pull } from "./schemas";

const failure = (what: string, out: GitOut) =>
  new Error(
    what + (out.stderr.trim() ? `: ${out.stderr.trim().split("\n").slice(-3).join(" ")}` : "."),
  );

/**
 * Merges two commits of the scratch repository. A conflicting file keeps its markers inside the
 * resulting tree. Every merge here names the head `remote` and the base `base`, so markers read alike.
 * `unsettled` names, in plain words, the files whose conflict markers cannot express: the stages
 * git leaves in the index tell a line conflict (all three sides, same regular mode) from the rest.
 */
async function trial(scratch: Scratch, ours: string, theirs: string, mergeBase?: string) {
  const out = await scratch.run([
    "merge-tree",
    "--write-tree",
    "-z",
    "--no-messages",
    ...(mergeBase ? [`--merge-base=${mergeBase}`] : []),
    ours,
    theirs,
  ]);
  const [tree = "", ...entries] = out.stdout.split("\0").filter(Boolean);
  // Exit 1 is a merge with conflicts; anything without a tree on the first line is a real failure.
  if (tree.length < 40 || tree.includes(" ")) throw failure("Could not merge the branches", out);
  const stages = new Map<string, Map<string, string>>();
  for (const entry of entries) {
    const [info = "", path = ""] = entry.split("\t");
    const [mode = "", , stage = ""] = info.split(" ");
    stages.set(path, (stages.get(path) ?? new Map()).set(stage, mode));
  }
  const unsettled: string[] = [];
  const marked: string[] = [];
  for (const [path, found] of stages) {
    const [base, mine, theirs] = ["1", "2", "3"].map((n) => found.get(n));
    const regular = mine === "100644" || mine === "100755";
    let why = "";
    if (base && !(mine && theirs)) why = "deleted on one side and changed on the other";
    else if (!base) why = "added on both sides with different content";
    else if (!regular || mine !== theirs || mine !== base)
      why = "changed in a way a text merge cannot show, such as a mode, link, submodule or rename";
    else if (
      !(await scratch.run(["cat-file", "-p", `${tree}:${path}`])).stdout
        .split("\n")
        .some((l) => l.startsWith("<<<<<<< "))
    )
      why = "binary, so it has no markers";
    if (why) unsettled.push(`${path}: ${why}`);
    else marked.push(path);
  }
  return { tree, files: marked, unsettled, clean: out.ok };
}

async function commit(gh: GitHub, scratch: Scratch, tree: string, parents: string[], text: string) {
  const out = await scratch.run(
    ["commit-tree", tree, ...parents.flatMap((p) => ["-p", p]), "-m", text],
    botIdentity(gh),
  );
  if (!out.ok) throw failure("Could not make the commit", out);
  return out.stdout.trim();
}

const markerLines = (text: string) =>
  text.split("\n").filter((l) => l.startsWith("<<<<<<< ") || l.startsWith(">>>>>>> "));

/**
 * The runtime's half of a merge conflict on a pull request of this repository: it merges the base
 * into the head in a throwaway repository. A clean merge is pushed at once. Otherwise the merge,
 * markers included, becomes the starting commit of a task's sandbox, so the task only edits files.
 */
export async function startMerge(
  gh: GitHub,
  line: Line,
  project: string,
  repo: string,
  pull: Pull,
) {
  if (pull.head.repo?.full_name !== repo) return undefined;
  const token = await gh.app.repoToken(repo, line.signal);
  const scratch = await Scratch.open();
  try {
    for (const [name, branch] of [
      ["remote", pull.head.ref],
      ["base", pull.base.ref],
    ] as const) {
      const out = await scratch.fetch(repo, token, `+refs/heads/${branch}:refs/heads/${name}`);
      if (!out.ok) throw failure(`Could not read ${branch}`, out);
    }
    const merged = await trial(scratch, "refs/heads/base", "refs/heads/remote");
    const sha = await commit(
      gh,
      scratch,
      merged.tree,
      ["refs/heads/remote", "refs/heads/base"],
      `Merge ${pull.base.ref} into ${pull.head.ref}`,
    );
    if (merged.clean) {
      const pushed = await scratch.push(repo, token, `${sha}:refs/heads/${pull.head.ref}`);
      if (!pushed.ok) throw failure("GitHub did not take the push", pushed);
      return { clean: true as const, sha };
    }
    await scratch.run(["update-ref", "refs/heads/merge", sha]);
    const { commonDir } = await locateRepo(project);
    const exported = await scratch.export(commonDir, "refs/heads/merge");
    if (!exported.ok) throw failure("Could not prepare the merge", exported);
    const task = await line.tasks.delegate(
      {
        project,
        title: `Resolve the merge conflict of ${repo}#${pull.number}`.slice(0, 140),
        brief: render(conflictTask, {
          base: pull.base.ref,
          head: pull.head.ref,
          repo,
          number: String(pull.number),
          files: merged.files.map((f) => `- ${f}`).join("\n"),
          unsettled: merged.unsettled.map((f) => `- ${f}`).join("\n") || "None.",
        }),
        sandbox: true,
      },
      line.signal,
      sha,
    );
    if (!("sandboxId" in task) || !task.sandboxId)
      throw new Error("The merge task has no sandbox.");
    gh.app.store.data.merges[task.sandboxId] = {
      repo,
      number: pull.number,
      branch: pull.head.ref,
      base: pull.base.ref,
      files: merged.files,
      unsettled: merged.unsettled,
    };
    await gh.app.store.save();
    return {
      clean: false as const,
      files: merged.files,
      unsettled: merged.unsettled,
      sandboxId: task.sandboxId,
    };
  } finally {
    await scratch.close();
  }
}

/**
 * The sandbox's resolution as a merge commit of the branch's current tip and the base's current
 * tip. The merge is computed again from those tips, so a branch that moved meanwhile still gets
 * the resolution when it applies. Markers left in a file that held them refuse the whole push.
 */
export async function resolution(
  gh: GitHub,
  scratch: Scratch,
  input: {
    box: SandboxRecord;
    merge: { files: string[]; branch: string; base: string };
    resolved: string;
    token: string;
    repo: string;
  },
) {
  const { box, merge, resolved } = input;
  const fetched = await scratch.fetch(
    input.repo,
    input.token,
    `+refs/heads/${merge.base}:refs/heads/base`,
  );
  if (!fetched.ok) throw failure(`Could not read ${merge.base}`, fetched);
  const again = await trial(scratch, "refs/heads/base", "refs/heads/remote");
  const current = await commit(
    gh,
    scratch,
    again.tree,
    ["refs/heads/remote", "refs/heads/base"],
    "merge",
  );
  const result = await trial(scratch, current, resolved, box.base);
  if (!result.clean)
    throw new Error(
      `The branch moved and the resolution conflicts in ${[...result.files, ...result.unsettled].join(", ") || "some files"}.`,
    );
  for (const file of merge.files) {
    const before = await scratch.run(["cat-file", "-p", `${box.base}:${file}`]);
    const after = await scratch.run(["cat-file", "-p", `${result.tree}:${file}`]);
    const left = new Set(markerLines(before.stdout));
    if (markerLines(after.stdout).some((l) => left.has(l)))
      throw new Error(`${file} still has conflict markers. Resolve them first.`);
  }
  return commit(
    gh,
    scratch,
    result.tree,
    ["refs/heads/remote", "refs/heads/base"],
    `Merge ${merge.base} into ${merge.branch}`,
  );
}

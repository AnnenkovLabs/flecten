import { join } from "node:path";
import { z } from "zod";
import { git } from "../../sandbox/git";
import type { SandboxRecord } from "../../sandbox/registry";
import type { Line } from "../line";
import { botIdentity, Scratch } from "./git";
import type { GitHub } from "./github";
import { resolution } from "./merge";
import { Created, Pull } from "./schemas";

const Pulls = Pull.array();
const failure = (what: string, out: { stderr: string }) =>
  new Error(
    what + (out.stderr.trim() ? `: ${out.stderr.trim().split("\n").slice(-3).join(" ")}` : "."),
  );

/** The sandbox was checked out with the person's line endings, and `Scratch` ignores their settings. */
async function lineEndings(path: string) {
  const args: string[] = [];
  for (const key of ["core.autocrlf", "core.eol"]) {
    const value = await git(path, ["config", "--get", key]);
    if (value.ok) args.push("-c", `${key}=${value.stdout.trim()}`);
  }
  return args;
}

/** Turns what the sandbox holds into one commit inside the scratch repository. The sandbox is only read. */
async function commit(
  scratch: Scratch,
  box: SandboxRecord,
  gh: GitHub,
  message: string,
  parent: string,
) {
  const identity = botIdentity(gh);
  const env = {
    GIT_WORK_TREE: box.path,
    GIT_INDEX_FILE: join(scratch.dir, "flecten-index"),
    ...identity,
  };
  for (const args of [
    ["read-tree", box.base],
    [...(await lineEndings(box.path)), "add", "-A"],
  ]) {
    const out = await scratch.run(args, env, box.path);
    if (!out.ok) throw failure("Could not read the sandbox", out);
  }
  const tree = (await scratch.run(["write-tree"], env, box.path)).stdout.trim();
  const before = (await scratch.run(["rev-parse", `${box.base}^{tree}`])).stdout.trim();
  if (!tree || tree === before) throw new Error("The sandbox has no changes.");
  const made = await scratch.run(["commit-tree", tree, "-p", parent, "-m", message], identity);
  if (!made.ok) throw failure("Could not make the commit", made);
  return { sha: made.stdout.trim(), tree };
}

export interface Publish {
  project: string;
  sandboxId: string;
  signal: AbortSignal;
}

async function context(gh: GitHub, line: Line, input: Publish) {
  const repo = await gh.repoOfProject(line, input.project);
  const box = await line.tasks.sandbox(input.project, input.sandboxId, input.signal);
  return {
    repo,
    box,
    base: gh.defaultBranch(repo),
    token: await gh.app.repoToken(repo, input.signal),
  };
}

/** A new branch off the sandbox's starting commit and a draft pull request for it. */
export async function openPull(
  gh: GitHub,
  line: Line,
  input: Publish & { title: string; body: string; closes?: number | undefined },
) {
  const { repo, box, base, token } = await context(gh, line, input);
  const scratch = await Scratch.open(box.commonDir);
  try {
    const fetched = await scratch.fetch(repo, token, `+refs/heads/${base}:refs/heads/base`);
    if (!fetched.ok) throw failure(`Could not read ${base}`, fetched);
    // Only commits GitHub already has may be the starting point; local work is never published by accident.
    const known = await scratch.run(["merge-base", "--is-ancestor", box.base, "refs/heads/base"]);
    if (!known.ok)
      throw new Error("The sandbox starts from commits that are not on GitHub. Push them first.");
    const { sha } = await commit(scratch, box, gh, input.title, box.base);
    let slug = "";
    for (const char of input.title.toLowerCase().slice(0, 40))
      slug += "abcdefghijklmnopqrstuvwxyz0123456789".includes(char)
        ? char
        : slug.endsWith("-")
          ? ""
          : "-";
    const branch = `flecten/${line.book.line.id}/${slug.endsWith("-") ? slug.slice(0, -1) : slug}-${crypto.randomUUID().slice(0, 4)}`;
    const pushed = await scratch.push(repo, token, `${sha}:refs/heads/${branch}`);
    if (!pushed.ok) throw failure("GitHub refused the push", pushed);
    const { data } = await gh.app.api.send(
      "POST",
      `/repos/${repo}/pulls`,
      token,
      Created.extend({ number: z.number().int() }),
      {
        body: {
          title: input.title,
          head: branch,
          base,
          draft: true,
          body: input.body + (input.closes ? `\n\nCloses #${input.closes}` : ""),
        },
        signal: input.signal,
      },
    );
    if (!data) throw new Error("GitHub did not open the pull request.");
    await gh.cards.opened(repo, data.number, data.html_url, box);
    return { repo, number: data.number, url: data.html_url, branch };
  } finally {
    await scratch.close();
  }
}

/** Adds the sandbox's work to the branch of an open pull request of this repository. Never a force push. */
export async function pushToPull(gh: GitHub, line: Line, input: Publish & { branch: string }) {
  const { repo, box, base, token } = await context(gh, line, input);
  if (input.branch === base) throw new Error("Never push to the default branch.");
  const owner = repo.split("/")[0];
  const { data: pulls } = await gh.app.api.send(
    "GET",
    `/repos/${repo}/pulls?state=open&head=${encodeURIComponent(`${owner}:${input.branch}`)}`,
    token,
    Pulls,
    { signal: input.signal },
  );
  const pull = pulls?.[0];
  if (!pull) throw new Error(`There is no open pull request for ${input.branch}.`);
  if (pull.head.repo?.full_name !== repo)
    throw new Error("This pull request comes from a fork. Its branch is not ours to push to.");
  const scratch = await Scratch.open(box.commonDir);
  try {
    const fetched = await scratch.fetch(
      repo,
      token,
      `+refs/heads/${input.branch}:refs/heads/remote`,
    );
    if (!fetched.ok) throw failure("Could not read the branch", fetched);
    const message = `${line.book.line.name}: ${pull.title}`;
    const local = await commit(scratch, box, gh, message, box.base);
    const merge = gh.app.store.data.merges[input.sandboxId];
    let sha = local.sha;
    if (merge) sha = await resolution(gh, scratch, { box, merge, resolved: sha, token, repo });
    else {
      const tip = (await scratch.run(["rev-parse", "refs/heads/remote"])).stdout.trim();
      if (tip !== box.base) {
        // The branch moved since the sandbox was cut: the sandbox's change is merged onto the new tip.
        const merged = await scratch.run([
          "merge-tree",
          "--write-tree",
          "--name-only",
          `--merge-base=${box.base}`,
          tip,
          local.sha,
        ]);
        if (!merged.ok) {
          const files = merged.stdout.split("\n\n")[0]?.split("\n").slice(1).join(", ");
          throw new Error(`The branch moved and the changes conflict in ${files || "some files"}.`);
        }
        const tree = merged.stdout.split("\n")[0]?.trim() ?? "";
        const made = await scratch.run(
          ["commit-tree", tree, "-p", tip, "-m", message],
          botIdentity(gh),
        );
        if (!made.ok) throw failure("Could not make the commit", made);
        sha = made.stdout.trim();
      }
    }
    const pushed = await scratch.push(repo, token, `${sha}:refs/heads/${input.branch}`);
    if (!pushed.ok) throw failure("GitHub did not take the push", pushed);
    if (merge) {
      delete gh.app.store.data.merges[input.sandboxId];
      await gh.app.store.save();
    }
    return { repo, number: pull.number, url: pull.html_url, sha };
  } finally {
    await scratch.close();
  }
}

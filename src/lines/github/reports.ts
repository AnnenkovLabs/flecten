import { z } from "zod";
import { GitHubError } from "./api";
import type { GitHub } from "./github";
import { mergeMethods } from "./merge-methods";
import { CheckRuns, Pull } from "./schemas";
import { fence } from "./wake";

const FILE_LIMIT = 100_000;
const short = (sha: string) => sha.slice(0, 10);
const who = (user: { login: string } | null | undefined) => user?.login ?? "unknown";
const absent = (error: unknown) => {
  if (error instanceof GitHubError && error.status === 404) return undefined;
  throw error;
};
const get = <T>(gh: GitHub, repo: string, path: string, schema: z.ZodType<T>) =>
  gh.get(repo, path, schema).then((r) => r.data);

export const Release = z.object({
  id: z.number().int(),
  tag_name: z.string(),
  name: z.string().nullish(),
  body: z.string().nullish(),
  draft: z.boolean(),
  prerelease: z.boolean(),
  published_at: z.string().nullish(),
  html_url: z.string(),
});

/** The latest release, drafts, and what has been merged since. */
export async function release(gh: GitHub, repo: string) {
  const list = (await get(gh, repo, `/repos/${repo}/releases?per_page=10`, Release.array())) ?? [];
  const latest = await get(gh, repo, `/repos/${repo}/releases/latest`, Release).catch(absent);
  const lines = [
    latest
      ? `Latest release: ${latest.tag_name} "${latest.name ?? ""}", published ${latest.published_at}. ${latest.html_url}`
      : "No release is published yet.",
    fence(
      list
        .map(
          (r) =>
            `- ${r.tag_name}${r.draft ? " (draft)" : r.prerelease ? " (prerelease)" : ""} ${r.name ?? ""} ${r.html_url}`,
        )
        .join("\n") || "No releases.",
    ),
  ];
  if (latest) {
    const Compare = z.object({
      total_commits: z.number(),
      commits: z.array(z.object({ sha: z.string(), commit: z.object({ message: z.string() }) })),
    });
    const branch = encodeURIComponent(gh.defaultBranch(repo));
    const since = await get(
      gh,
      repo,
      `/repos/${repo}/compare/${encodeURIComponent(latest.tag_name)}...${branch}?per_page=100`,
      Compare,
    );
    lines.push(
      `${since?.total_commits ?? 0} commits on ${gh.defaultBranch(repo)} since ${latest.tag_name}:`,
      fence(
        (since?.commits ?? [])
          .map((c) => `- ${short(c.sha)} ${c.commit.message.split("\n")[0]}`)
          .join("\n") || "None.",
      ),
    );
  }
  return lines.join("\n\n");
}

/** Workflow runs of a branch, or the jobs of one run. */
export async function workflow(gh: GitHub, repo: string, branch?: string, run?: number) {
  if (run) {
    const Jobs = z.object({
      jobs: z.array(
        z.object({
          id: z.number().int(),
          name: z.string(),
          status: z.string(),
          conclusion: z.string().nullish(),
          steps: z
            .array(z.object({ name: z.string(), conclusion: z.string().nullish() }))
            .default([]),
        }),
      ),
    });
    const found = await get(gh, repo, `/repos/${repo}/actions/runs/${run}/jobs?per_page=100`, Jobs);
    return (
      (found?.jobs ?? [])
        .map((j) => {
          const failed = j.steps.filter((s) => s.conclusion === "failure").map((s) => s.name);
          return `- ${j.name}: ${j.conclusion ?? j.status} (job ${j.id})${failed.length ? `, failed steps: ${failed.join(", ")}` : ""}`;
        })
        .join("\n") || "No jobs."
    );
  }
  const Runs = z.object({
    workflow_runs: z.array(
      z.object({
        id: z.number().int(),
        name: z.string().nullish(),
        status: z.string(),
        conclusion: z.string().nullish(),
        head_sha: z.string(),
        event: z.string(),
        run_attempt: z.number().default(1),
        created_at: z.string(),
      }),
    ),
  });
  const on = branch ?? gh.defaultBranch(repo);
  const found = await get(
    gh,
    repo,
    `/repos/${repo}/actions/runs?branch=${encodeURIComponent(on)}&per_page=30`,
    Runs,
  );
  return [
    `Workflow runs on ${on}, newest first:`,
    (found?.workflow_runs ?? [])
      .map(
        (r) =>
          `- ${r.name ?? "workflow"}: ${r.conclusion ?? r.status} (run ${r.id}, attempt ${r.run_attempt}, ${r.event}, ${short(r.head_sha)}, ${r.created_at})`,
      )
      .join("\n") || "None.",
  ].join("\n");
}

/** What guards a branch, how the repository merges, and which community files it has. */
export async function rules(gh: GitHub, repo: string, ref?: string) {
  const branch = ref ?? gh.defaultBranch(repo);
  const name = encodeURIComponent(branch);
  const Rule = z.object({
    type: z.string(),
    parameters: z.record(z.string(), z.unknown()).optional(),
  });
  const Tree = z.object({ tree: z.array(z.object({ path: z.string(), type: z.string() })) });
  const set = await get(gh, repo, `/repos/${repo}/rules/branches/${name}`, Rule.array());
  const info = await get(
    gh,
    repo,
    `/repos/${repo}/branches/${name}`,
    z.object({ protected: z.boolean() }),
  );
  const methods = await mergeMethods(gh, repo);
  const tree = await get(gh, repo, `/repos/${repo}/git/trees/${name}?recursive=1`, Tree);
  const files = (tree?.tree ?? []).filter((f) => {
    const depth = f.path.split("/").length;
    return (
      f.type === "blob" &&
      (depth === 1 || f.path.startsWith(".github/") || (depth === 2 && f.path.startsWith("docs/")))
    );
  });
  return [
    `Branch ${branch}: ${info?.protected ? "protected" : "not protected"}.`,
    `Merge methods allowed: ${methods.allowed.join(", ")}; usual: ${methods.usual}.`,
    "Rules that apply:",
    (set ?? [])
      .map(
        (r) =>
          `- ${r.type}${r.parameters ? `: ${JSON.stringify(r.parameters).slice(0, 500)}` : ""}`,
      )
      .join("\n") || "None.",
    "Files at the root, in .github/ and in docs/:",
    fence(files.map((f) => f.path).join("\n")),
  ].join("\n");
}

export async function labels(gh: GitHub, repo: string) {
  const Label = z.object({ name: z.string(), description: z.string().nullish() });
  const list = await get(gh, repo, `/repos/${repo}/labels?per_page=100`, Label.array());
  return fence(
    (list ?? []).map((l) => `- ${l.name}: ${l.description ?? ""}`).join("\n") || "No labels.",
  );
}

/** A file or a folder at a ref, through the API, without a checkout. */
export async function files(gh: GitHub, repo: string, path = "", ref?: string) {
  const at = path.split("/").filter(Boolean).map(encodeURIComponent).join("/");
  const query = ref ? `?ref=${encodeURIComponent(ref)}` : "";
  const Entry = z.object({ path: z.string(), type: z.string(), size: z.number().default(0) });
  const File = Entry.extend({ content: z.string().default(""), encoding: z.string().optional() });
  const found = await get(
    gh,
    repo,
    `/repos/${repo}/contents/${at}${query}`,
    z.union([Entry.array(), File]),
  );
  if (!found) return "Not found.";
  if (Array.isArray(found))
    return found.map((e) => `- ${e.path}${e.type === "dir" ? "/" : ` (${e.size})`}`).join("\n");
  if (found.encoding !== "base64") return `${found.path} is too large to read here.`;
  const text = Buffer.from(found.content, "base64").toString("utf8");
  return text.length > FILE_LIMIT
    ? `${fence(text.slice(0, FILE_LIMIT))}\n[Cut at ${FILE_LIMIT} characters.]`
    : fence(text);
}

/** Open pull requests with the state of their checks; all of one author in one answer. */
export async function pulls(gh: GitHub, repo: string, author?: string) {
  const list = await get(gh, repo, `/repos/${repo}/pulls?state=open&per_page=100`, Pull.array());
  const mine = (list ?? []).filter((p) => !author || p.user?.login === author);
  const rows: string[] = [];
  for (let at = 0; at < mine.length; at += 8) {
    const page = mine.slice(at, at + 8).map(async (p) => {
      const found = await get(
        gh,
        repo,
        `/repos/${repo}/commits/${p.head.sha}/check-runs?per_page=100`,
        CheckRuns,
      );
      const runs = found?.check_runs ?? [];
      const failing = runs.filter(
        (r) => r.conclusion === "failure" || r.conclusion === "timed_out",
      );
      const pending = runs.filter((r) => r.status !== "completed").length;
      const state = failing.length
        ? `failing: ${failing.map((r) => `${r.name} (job ${r.id})`).join(", ")}`
        : pending
          ? `${pending} still running`
          : runs.length
            ? `${runs.length} passed or skipped`
            : "no checks";
      return `- #${p.number} ${p.title} (${who(p.user)}, ${p.base.ref} <- ${p.head.ref}${p.draft ? ", draft" : ""}) checks: ${state}`;
    });
    rows.push(...(await Promise.all(page)));
  }
  return rows.length ? fence(rows.join("\n")) : "No open pull requests.";
}

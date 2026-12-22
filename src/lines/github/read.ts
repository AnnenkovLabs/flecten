import type { z } from "zod";
import type { GitHub } from "./github";
import { CheckRuns, Comment, Issue, Pull, PullFile, Review, Search } from "./schemas";
import { fence } from "./wake";

const DIFF_LIMIT = 200_000;
const who = (user: { login: string } | null) => user?.login ?? "unknown";

export interface Read {
  repo: string;
  number?: number | undefined;
  query?: string | undefined;
  ref?: string | undefined;
  job?: number | undefined;
}
const need = <T>(value: T | undefined, name: string): T => {
  if (value === undefined || value === "") throw new Error(`Give ${name}.`);
  return value;
};

/** Read-only views of GitHub for the model. Everything in them was written by other people. */
export async function read(gh: GitHub, operation: string, a: Read) {
  const { repo } = a;
  const get = <T>(path: string, schema: z.ZodType<T>) =>
    gh.get(repo, path, schema).then((r) => r.data);
  const text = (path: string, accept?: string) =>
    gh.get(repo, path, "text", accept ? { accept } : {}).then((r) => r.data ?? "");
  const number = () => need(a.number, "number");
  switch (operation) {
    case "search": {
      const q = encodeURIComponent(`${need(a.query, "query")} repo:${repo}`);
      const found = await get(`/search/issues?q=${q}&per_page=20`, Search);
      return (
        (found?.items ?? [])
          .map(
            (i) =>
              `#${i.number} ${i.title} (${i.state}${i.pull_request ? ", pull request" : ""}, ${who(i.user)}) ${i.html_url}`,
          )
          .join("\n") || "Nothing found."
      );
    }
    case "issue": {
      const n = number();
      const issue = await get(`/repos/${repo}/issues/${n}`, Issue);
      const comments = await get(
        `/repos/${repo}/issues/${n}/comments?per_page=100`,
        Comment.array(),
      );
      return [
        `#${n} ${issue?.title} (${issue?.state}, ${who(issue?.user ?? null)}; labels: ${issue?.labels.map((l) => l.name).join(", ") || "none"})`,
        fence(issue?.body ?? ""),
        ...(comments ?? []).map((c) => `Comment ${c.id} by ${who(c.user)}:\n${fence(c.body)}`),
      ].join("\n\n");
    }
    case "pull": {
      const n = number();
      const pull = await get(`/repos/${repo}/pulls/${n}`, Pull);
      if (!pull) return "Not found.";
      const reviews = await get(`/repos/${repo}/pulls/${n}/reviews?per_page=100`, Review.array());
      const inline = await get(`/repos/${repo}/pulls/${n}/comments?per_page=100`, Comment.array());
      const files = await get(`/repos/${repo}/pulls/${n}/files?per_page=100`, PullFile.array());
      const checks = await get(
        `/repos/${repo}/commits/${pull.head.sha}/check-runs?per_page=100`,
        CheckRuns,
      );
      return [
        `#${n} ${pull.title} (${pull.state}${pull.draft ? ", draft" : ""}, ${who(pull.user)}; ${pull.base.ref} <- ${pull.head.ref}, ${pull.head.repo?.full_name === repo ? "same repository" : "from a fork"}; mergeable: ${pull.mergeable_state ?? "unknown"})`,
        fence(pull.body),
        `Files: ${(files ?? []).map((f) => f.filename).join(", ")}`,
        ...(reviews ?? []).map((r) => `Review by ${who(r.user)} (${r.state}):\n${fence(r.body)}`),
        ...(inline ?? []).map((c) => `Review comment ${c.id} by ${who(c.user)}:\n${fence(c.body)}`),
        "Checks:\n" +
          (checks?.check_runs ?? [])
            .map((c) => `- ${c.name}: ${c.conclusion ?? c.status} (job ${c.id})`)
            .join("\n"),
      ].join("\n\n");
    }
    case "diff": {
      const diff = await text(`/repos/${repo}/pulls/${number()}`, "application/vnd.github.diff");
      return diff.length > DIFF_LIMIT
        ? diff.slice(0, DIFF_LIMIT) +
            `\n[Cut at ${DIFF_LIMIT} characters; the full diff is ${diff.length}.]`
        : diff;
    }
    case "checks": {
      const checks = await get(
        `/repos/${repo}/commits/${encodeURIComponent(need(a.ref, "ref"))}/check-runs?per_page=100`,
        CheckRuns,
      );
      return (
        (checks?.check_runs ?? [])
          .map(
            (c) =>
              `- ${c.name}: ${c.conclusion ?? c.status} (job ${c.id}) ${c.output?.title ?? ""}`,
          )
          .join("\n") || "No checks."
      );
    }
    case "log": {
      const log = await text(`/repos/${repo}/actions/jobs/${need(a.job, "job")}/logs`);
      return fence(log.trimEnd().split("\n").slice(-400).join("\n"));
    }
  }
  throw new Error(`Unknown operation: ${operation}`);
}

import { z } from "zod";
import description from "../../../prompts/tool-description-lines-github.md" with { type: "text" };
import type { ToolContext } from "../../tools/types";
import { defineTool } from "../../tools/types";
import { askPerson } from "../ask-person";
import type { Line } from "../line";
import { ALERT_KINDS, alerts } from "./alerts";
import type { GitHub } from "./github";
import { explain } from "./permissions";
import { openPull, pushToPull } from "./publish";
import { read } from "./read";
import { files, labels as listLabels, pulls, release, rules, workflow } from "./reports";
import { CheckRuns, Created, Issue, Pull } from "./schemas";
import { WRITES, type Write, write } from "./write";
import { need, requireFields } from "./writing";

const BODY_LIMIT = 60_000;
const THREAD_READS = ["search", "issue", "pull", "diff", "checks", "log"] as const;
/** `labels` reads without a `labels` list and writes with one. */
const READS = [
  ...THREAD_READS,
  "pulls",
  "workflow",
  "alerts",
  "release",
  "rules",
  "labels",
  "files",
] as const;
const Args = z.object({
  operation: z.enum([...READS, "reply", "check", "push", "open_pr", "describe", ...WRITES]),
  repo: z.string().optional(),
  query: z.string().optional(),
  number: z.number().int().positive().optional(),
  ref: z.string().optional(),
  job: z.number().int().positive().optional(),
  body: z.string().max(BODY_LIMIT).optional(),
  sha: z.string().optional(),
  name: z.string().optional(),
  status: z.enum(["queued", "in_progress", "completed"]).optional(),
  conclusion: z
    .enum(["success", "failure", "neutral", "cancelled", "skipped", "timed_out", "action_required"])
    .optional(),
  title: z.string().optional(),
  summary: z.string().optional(),
  labels: z.array(z.string()).optional(),
  project: z.string().optional(),
  sandboxId: z.string().optional(),
  branch: z.string().optional(),
  closes: z.number().int().positive().optional(),
  author: z.string().optional(),
  path: z.string().optional(),
  kind: z.enum(ALERT_KINDS).optional(),
  run: z.number().int().positive().optional(),
  numbers: z.array(z.number().int().positive()).min(1).max(30).optional(),
  method: z.enum(["merge", "squash", "rebase"]).optional(),
  verdict: z.enum(["approve", "request_changes", "comment"]).optional(),
  comments: z
    .array(
      z.object({
        path: z.string(),
        line: z.number().int().positive(),
        start_line: z.number().int().positive().optional(),
        body: z.string().max(BODY_LIMIT),
      }),
    )
    .max(100)
    .optional(),
  reviewers: z.array(z.string()).optional(),
  teams: z.array(z.string()).optional(),
  assignees: z.array(z.string()).optional(),
  reason: z.string().optional(),
  tag: z.string().optional(),
});
type Args = z.infer<typeof Args>;
/** What each operation cannot do without besides `repo`, checked before anyone is asked. */
const NEEDS: Partial<Record<Args["operation"], (string | string[])[]>> = {
  search: ["query"],
  issue: ["number"],
  pull: ["number"],
  diff: ["number"],
  checks: ["ref"],
  log: ["job"],
  reply: ["number", "body"],
  check: ["sha", "name", "status"],
  push: ["project", "sandboxId"],
  open_pr: ["project", "sandboxId", "title"],
  describe: ["number", "body"],
  review: ["number", "verdict"],
  rerun: ["run"],
  ready: ["number"],
  update_branch: ["number"],
  request_reviewers: ["number", ["reviewers", "teams"]],
  close: ["number"],
  reopen: ["number"],
  issue_create: ["title"],
  issue_edit: ["number"],
  release_draft: ["tag"],
  release_publish: ["tag"],
  dismiss_alert: ["kind", "number", "reason"],
  merge: [["number", "numbers"]],
};
/** What a watch gets: the reading half. */
const ReadArgs = Args.extend({ operation: z.enum(READS) });

function ask(ctx: ToolContext, what: string, target: string) {
  return askPerson(ctx, {
    action: "network",
    tool: "github",
    target,
    risks: [{ id: `github-${what}`, label: `GitHub: ${what}`, detail: "This changes GitHub." }],
  });
}

export function githubTool(line: Line, gh: GitHub, readOnly = false) {
  const own = (repo: string | undefined) => gh.ownedRepo(line, need(repo, "repo"));

  /** The turn started in Flecten, or traces back to the person's own GitHub account, label or setting. */
  const personal = (repo: string, number?: number, labels = false) => {
    const origin = gh.originOf(line);
    if (line.book.current?.background === false) return true;
    if (!origin || origin.repo !== repo) return false;
    return origin.person || (labels && !!origin.triage && origin.number === number);
  };
  const reply = (repo: string, number?: number) => {
    const origin = gh.originOf(line);
    const same = origin?.repo === repo && (number === undefined || origin.number === number);
    if (line.book.current?.background !== false && !(same && origin?.reply))
      throw new Error("Ask the person first.");
  };

  /**
   * Alerts name open holes. A turn that may post on GitHub without asking, and that the person did
   * not start, never sees them.
   */
  const guardAlerts = () => {
    const origin = gh.originOf(line);
    if (line.book.current?.background !== false && origin?.reply && !origin.person)
      throw new Error(
        "Security alerts are not read in a turn someone else started. Ask the person.",
      );
  };

  async function report(a: Args, repo: string) {
    switch (a.operation) {
      case "pulls":
        return pulls(gh, repo, a.author);
      case "workflow":
        return workflow(gh, repo, a.ref, a.run);
      case "alerts":
        guardAlerts();
        return alerts(gh, repo, a.kind);
      case "release":
        return release(gh, repo);
      case "rules":
        return rules(gh, repo, a.ref);
      case "labels":
        return listLabels(gh, repo);
      case "files":
        return files(gh, repo, a.path, a.ref);
      default:
        return read(gh, a.operation, {
          repo,
          number: a.number,
          query: a.query,
          ref: a.ref,
          job: a.job,
        });
    }
  }

  function requireArgs(a: Args) {
    const op = a.operation;
    const publishes = op === "push" || op === "open_pr";
    requireFields(op, a, [
      ...(publishes ? [] : ["repo"]),
      ...(op === "labels" ? (a.labels ? ["number"] : []) : (NEEDS[op] ?? [])),
      ...(op === "check" && a.status === "completed" ? ["conclusion"] : []),
      // A prepared merge knows its branch.
      ...(op === "push" && !gh.app.store.data.merges[a.sandboxId ?? ""] ? ["branch"] : []),
    ]);
  }

  async function run(a: Args, ctx: ToolContext): Promise<string> {
    const op = a.operation;
    const reads = (READS as readonly string[]).includes(op) && !(op === "labels" && a.labels);
    if (!reads && readOnly) throw new Error("A watch only reads. Report what should be done.");
    requireArgs(a);
    if (reads) return report(a, await own(a.repo));
    if ((WRITES as readonly string[]).includes(op)) {
      const repo = await own(a.repo);
      return write(
        {
          gh,
          repo,
          signal: ctx.signal,
          personal: (number) => personal(repo, number),
          ask: (what, target) => ask(ctx, what, target),
        },
        op as Write,
        a,
      );
    }
    if (op === "push" || op === "open_pr") {
      const project = need(a.project, "project");
      const repo = await gh.repoOfProject(line, project);
      const sandboxId = need(a.sandboxId, "sandboxId");
      // A merge the runtime prepared for the person's own pull request needs no approval, unless
      // part of it is a conflict that markers cannot settle.
      const merge = op === "push" ? gh.app.store.data.merges[sandboxId] : undefined;
      if (merge?.unsettled.length)
        await ask(
          ctx,
          op,
          `Push the merge of ${merge.base} into ${merge.branch} in ${repo}. These files clashed without markers: ${merge.unsettled.join("; ")}`,
        );
      else if (!merge && !personal(repo))
        await ask(
          ctx,
          op,
          op === "push"
            ? `Push the finished work to ${a.branch ?? "its branch"} in ${repo}`
            : `Open a draft pull request in ${repo}: ${a.title ?? ""}`,
        );
      const base = { project, sandboxId, signal: ctx.signal };
      if (op === "push") {
        const branch = merge?.branch ?? need(a.branch, "branch");
        const done = await pushToPull(gh, line, { ...base, branch });
        return `Pushed to ${branch} of ${done.repo}#${done.number}. ${done.url}`;
      }
      const done = await openPull(gh, line, {
        ...base,
        title: need(a.title, "title"),
        body: a.body ?? "",
        closes: a.closes,
      });
      return `Opened draft pull request ${done.repo}#${done.number} on ${done.branch}. ${done.url}`;
    }
    const repo = await own(a.repo);
    const number = op === "check" ? 0 : need(a.number, "number");
    const api = gh.app.api;
    const token = await gh.app.repoToken(repo, ctx.signal);
    if (op === "reply") {
      reply(repo, number);
      const { data } = await gh.get(repo, `/repos/${repo}/issues/${number}`, Issue);
      const url = await gh.comments.reply(
        line.book.line.id,
        repo,
        number,
        need(a.body, "body"),
        !!data?.pull_request,
      );
      return url ? `Posted ${url}` : "Updated your comment.";
    }
    if (op === "check") {
      reply(repo);
      const name = `Flecten: ${need(a.name, "name")}`;
      const sha = need(a.sha, "sha");
      const status = need(a.status, "status");
      const output = { title: a.title ?? name, summary: a.summary ?? "" };
      const found = await api.send(
        "GET",
        `/repos/${repo}/commits/${sha}/check-runs?check_name=${encodeURIComponent(name)}&per_page=100`,
        token,
        CheckRuns,
        { signal: ctx.signal },
      );
      const mine = found.data?.check_runs.find((c) => c.app?.slug === gh.app.app?.slug);
      const body = {
        name,
        head_sha: sha,
        status,
        ...(a.conclusion ? { conclusion: a.conclusion } : {}),
        output,
      };
      await api.send(
        mine ? "PATCH" : "POST",
        mine ? `/repos/${repo}/check-runs/${mine.id}` : `/repos/${repo}/check-runs`,
        token,
        Created.partial(),
        { body, signal: ctx.signal },
      );
      return mine ? "Updated the check run." : "Created the check run.";
    }
    if (op === "describe") {
      if (!personal(repo, number))
        await ask(ctx, op, `Replace the description of ${repo}#${number} with: ${a.body ?? ""}`);
      await api.send("PATCH", `/repos/${repo}/pulls/${number}`, token, Pull, {
        body: { body: need(a.body, "body") },
        signal: ctx.signal,
      });
      return "Replaced the description.";
    }
    if (!personal(repo, number, true))
      await ask(
        ctx,
        op,
        `Set the labels of ${repo}#${number} to: ${a.labels?.join(", ") || "none"}`,
      );
    const labels = need(a.labels, "labels");
    const existing = await gh.get(
      repo,
      `/repos/${repo}/labels?per_page=100`,
      z.object({ name: z.string() }).array(),
    );
    const known = new Set(existing.data?.map((l) => l.name));
    const missing = labels.filter((l) => !known.has(l));
    if (missing.length)
      throw new Error(`These labels do not exist in ${repo}: ${missing.join(", ")}`);
    await api.send("PUT", `/repos/${repo}/issues/${number}/labels`, token, z.unknown(), {
      body: { labels },
      signal: ctx.signal,
    });
    return "Set the labels.";
  }

  return defineTool({
    name: "github",
    description,
    schema: readOnly ? ReadArgs : Args,
    mutating: !readOnly,
    provenance: () => ({ source: "web", ref: "GitHub" }),
    timeoutMs: () => 5 * 60_000,
    async execute(args, ctx) {
      const repo = args.repo ?? "";
      const output = await run(args as Args, ctx).catch((error) => {
        throw explain(gh, repo, error);
      });
      return { ok: true, output };
    },
  });
}

import type { z } from "zod";
import common from "../../../prompts/tool-description-github.md" with { type: "text" };
import closing from "../../../prompts/tool-description-github-closing.md" with { type: "text" };
import watching from "../../../prompts/tool-description-github-watch.md" with { type: "text" };
import { type Pull, PullActSchema, type PullComment, type PullDetail } from "../../../shared/git";
import type { pullService } from "../../app/pull-service";
import type { ToolResult } from "../../core/types";
import { gitError, run } from "../../git/exec";
import { failedLogs } from "../../github/logs";
import { readPull } from "../../github/read";
import { redact } from "../../util/redact";
import { defineTool, type Tool, type ToolContext } from "../types";
import { GitHubToolSchema, SubagentGitHubToolSchema } from "./schema";

type Pulls = ReturnType<typeof pullService>;
type Args = z.infer<typeof GitHubToolSchema>;

const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

const described = (...parts: string[]) => parts.map((part) => part.trim()).join("\n\n");

function result(output: string, url: string): ToolResult {
  return { ok: true, output: redact(output), provenance: { source: "web", ref: redact(url) } };
}

function summary(pull: Pull) {
  return [
    `# ${pull.repo}#${pull.number}: ${pull.title}`,
    "",
    `URL: ${pull.url}`,
    `Author: ${pull.author}`,
    `State: ${pull.state}`,
    `Draft: ${pull.draft}`,
    `Base branch: ${pull.base}`,
    `Head branch: ${pull.head}`,
    `Head commit: ${pull.headSha}`,
    `Checks: ${pull.checks}`,
    `Review: ${pull.review}`,
    `Merge state: ${pull.merge}`,
    `Unresolved threads: ${pull.unresolved}`,
    `Insertions: ${pull.insertions}`,
    `Deletions: ${pull.deletions}`,
    `Updated at: ${pull.updatedAt}`,
  ].join("\n");
}

function comment(entry: PullComment) {
  return `- Author: ${entry.author}\n  URL: ${entry.url}\n  Created at: ${entry.createdAt}\n  Body: ${entry.body.split("\n").join("\n  ")}`;
}

function detail(value: PullDetail) {
  const { pull, threads, checks, reviews, comments } = value;
  const open = threads.filter((thread) => !thread.resolved);
  const failed = checks.filter((check) => check.state === "failed");
  const other = checks.filter((check) => check.state !== "failed");
  return [
    summary(pull),
    `## Open review threads (${open.length})`,
    ...open.map((thread) =>
      [
        `### Thread ${thread.id}`,
        `Path: ${thread.path}`,
        `Line: ${thread.line ?? "unknown"}`,
        `Outdated: ${thread.outdated}`,
        "Diff hunk:",
        thread.hunk,
        ...thread.comments.map(comment),
      ].join("\n"),
    ),
    `## Failed checks (${failed.length})`,
    ...failed.map((check) =>
      [
        `- Name: ${check.name}`,
        `  ID: ${check.id}`,
        `  Required: ${check.required}`,
        check.description ? `  Description: ${check.description}` : "",
        check.url ? `  URL: ${check.url}` : "",
      ]
        .filter(Boolean)
        .join("\n"),
    ),
    `## Other checks (${other.length})`,
    ...(["passed", "skipped", "pending", "action_required"] as const).map(
      (state) => `- ${state}: ${other.filter((check) => check.state === state).length}`,
    ),
    `Resolved threads: ${threads.length - open.length}`,
    `## Reviews (${reviews.length})`,
    ...reviews.map((entry) => `${comment(entry)}\n  Verdict: ${entry.verdict}`),
    `## Comments (${comments.length})`,
    ...comments.map(comment),
    "## Details",
    `Labels: ${value.labels.join(", ")}`,
    `Requested reviewers: ${value.reviewers.join(", ")}`,
    `Merge methods: ${value.methods.join(", ")}`,
    `Auto-merge: ${value.autoMerge}`,
    `Can write: ${value.canWrite}`,
    `Truncated: ${value.truncated}`,
    "## Description",
    value.body,
  ].join("\n\n");
}

function requiredFields(operation: Args["operation"]): (keyof Args)[] {
  switch (operation) {
    case "create":
      return ["title", "body"];
    case "comment":
      return ["body"];
    case "reply":
      return ["threadId", "body"];
    case "review":
      return ["verdict"];
    case "merge":
      return ["number", "method", "headSha"];
    default:
      return [];
  }
}

async function execute(pulls: Pulls, args: Args, context: ToolContext) {
  const { operation } = args;
  const missing = requiredFields(operation).filter(
    (field) =>
      args[field] === undefined ||
      (field !== "body" && args[field] === "") ||
      (field === "body" && operation !== "create" && !args.body?.trim()),
  );
  if (missing.length) return fail(`${operation} needs ${missing.join(", ")}.`);
  if (operation === "create") {
    const late = (["labels", "reviewers"] as const).filter((field) => args[field]?.length);
    if (late.length)
      return fail(
        `create does not set ${late.join(", ")}. Create without them, then set them with update.`,
      );
  }
  if (context.permissionActor && (operation === "watch" || operation === "unwatch"))
    return fail(`${operation} is available in the chat.`);
  const { cwd } = context;
  const signal = AbortSignal.any([context.signal, AbortSignal.timeout(120_000)]);
  const sessionId = context.approvalSessionId ?? context.sessionId;
  if (operation === "create") {
    const { pull, opened } = await pulls.createAt(
      cwd,
      sessionId,
      {
        title: args.title!,
        body: args.body!,
        base: args.base,
        draft: args.draft,
      },
      signal,
    );
    return result(`${summary(pull)}\n\nOpened: ${opened}`, pull.url);
  }
  if (operation === "list") {
    const { repo, pulls: list } = await pulls.listAt(
      cwd,
      { state: args.state ?? "open", query: args.query, limit: 30 },
      signal,
    );
    return result(
      [`# Pull requests (${list.length})`, ...list.map(summary)].join("\n\n"),
      `https://${repo.host}/${repo.repo}/pulls`,
    );
  }
  const { repo, number } = await pulls.target(cwd, args.number, signal);
  const act = async (input: Record<string, unknown>) =>
    pulls.actAt(repo, PullActSchema.parse({ ...input, number }), { sessionId }, signal);
  switch (operation) {
    case "view": {
      const value = await readPull(repo, number, signal);
      return result(detail(value), value.pull.url);
    }
    case "diff": {
      const response = await run(
        "gh",
        cwd,
        ["pr", "diff", String(number), "--repo", `${repo.host}/${repo.repo}`],
        { signal, timeoutMs: 30_000 },
      );
      if (!response.ok) throw gitError(response);
      return result(
        `# Pull request diff\n\n${response.stdout}${response.truncated ? "\n\nDiff truncated." : ""}`,
        `https://${repo.host}/${repo.repo}/pull/${number}`,
      );
    }
    case "logs": {
      const logs = await failedLogs(repo, number, args.check, 200, signal);
      return result(`# Failed check logs\n\n${logs.output}`, logs.url);
    }
    case "update": {
      if (args.state === "merged" || args.state === "all")
        return fail("update needs state open or closed.");
      const { pull } = await pulls.updateAt(
        repo,
        number,
        { ...args, state: args.state },
        sessionId,
        signal,
      );
      return result(summary(pull), pull.url);
    }
    case "review": {
      const { pull } = await pulls.reviewAt(
        repo,
        number,
        { ...args, verdict: args.verdict! },
        signal,
      );
      return result(summary(pull), pull.url);
    }
    case "watch":
    case "unwatch": {
      const links = await pulls.setWatch(sessionId, repo, number, operation === "watch", signal);
      const link = links[sessionId]?.find(
        (entry) =>
          entry.pull.repo.toLowerCase() === repo.repo.toLowerCase() && entry.pull.number === number,
      );
      if (!link) return fail("The chat has no pull request link.");
      return result(`${summary(link.pull)}\n\nWatching: ${link.watching}`, link.pull.url);
    }
    case "reply": {
      let { pull } = await act(args);
      if (args.resolved !== undefined) ({ pull } = await act({ ...args, operation: "resolve" }));
      return result(summary(pull), pull.url);
    }
    default: {
      const { pull } = await act(args);
      return result(summary(pull), pull.url);
    }
  }
}

export function githubTool(pulls: () => Pulls | undefined) {
  return defineTool({
    name: "github",
    description: described(common, watching, closing),
    schema: GitHubToolSchema,
    mutating: true,
    timeoutMs: () => 120_000,
    execute: (args, context) => {
      const service = pulls();
      if (!service) throw new Error("Pull requests are unavailable in this runtime.");
      return execute(service, args, context);
    },
  });
}

export function githubForSubagent(tool: Tool): Tool {
  if (tool.name !== "github" || tool.source !== "builtin" || tool.schema !== GitHubToolSchema)
    return tool;
  return defineTool({
    name: tool.name,
    description: described(common, closing),
    schema: SubagentGitHubToolSchema,
    mutating: tool.mutating,
    timeoutMs: () => 120_000,
    execute: tool.execute,
  });
}

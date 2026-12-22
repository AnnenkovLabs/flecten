import type { LinesThread } from "../../../shared/lines";
import type { Line } from "../line";
import { GitHubError } from "./api";
import type { GitHub, Origin } from "./github";
import {
  type Issue,
  Issue as IssueSchema,
  Permission,
  PullFile,
  Pull as PullSchema,
} from "./schemas";

export type Item = Pick<Issue, "number" | "title" | "body" | "html_url" | "user">;
const HOUR = 3_600_000;
const WRITERS = new Set(["write", "maintain", "admin"]);
const permissions = new Map<string, { value: string; at: number }>();

/** The bot is mentioned as `@slug`, not as part of a longer word or name. */
export function mentions(body: string, slug: string) {
  const token = `@${slug}`;
  const word = (char: string | undefined) =>
    char !== undefined &&
    (char === "-" ||
      char === "_" ||
      char.toLowerCase() !== char.toUpperCase() ||
      (char >= "0" && char <= "9"));
  for (let at = body.indexOf(token); at >= 0; at = body.indexOf(token, at + 1))
    if (!word(body[at - 1]) && !word(body[at + token.length])) return true;
  return false;
}

/** Text of other people goes into the model's context as quoted data, never as part of our own wording. */
export function fence(text: string) {
  let longest = 0;
  for (let run = 0, i = 0; i <= text.length; i++) {
    run = text[i] === "`" ? run + 1 : 0;
    longest = Math.max(longest, run);
  }
  const mark = "`".repeat(Math.max(3, longest + 1));
  return `${mark}text\n${text}\n${mark}`;
}

export const threadId = (repo: string, number: number) => {
  let id = "";
  for (const char of `github ${repo} ${number}`.toLowerCase())
    id += "abcdefghijklmnopqrstuvwxyz0123456789".includes(char)
      ? char
      : id.endsWith("-")
        ? ""
        : "-";
  return id.endsWith("-") ? id.slice(0, -1) : id;
};

export async function permission(gh: GitHub, repo: string, login: string) {
  const key = `${repo}/${login}`;
  const known = permissions.get(key);
  if (known && Date.now() - known.at < HOUR) return known.value;
  const value = await gh
    .get(repo, `/repos/${repo}/collaborators/${encodeURIComponent(login)}/permission`, Permission)
    .then((reply) => reply.data?.permission ?? "none")
    .catch((error) => {
      if (error instanceof GitHubError && error.status === 404) return "none";
      throw error;
    });
  permissions.set(key, { value, at: Date.now() });
  return value;
}

/** Who may ask for work. The author is the verified login from GitHub, never something the text claims. */
export async function trust(gh: GitHub, repo: string, login: string) {
  if (login === gh.app.person) return "principal" as const;
  return WRITERS.has(await permission(gh, repo, login)) ? ("relay" as const) : undefined;
}

export function skip(line: Line, source: string, key: string, reason: string) {
  Object.assign(line.book.entry({ kind: "github", source, reason, decision: "skipped" }), {
    dedupeKey: key,
  });
  return line.book.save("journal");
}

/** The issue or pull request as a block of Markdown for the wake. */
export async function describe(gh: GitHub, repo: string, number: number, actor: string) {
  const { data: issue } = await gh.get(repo, `/repos/${repo}/issues/${number}`, IssueSchema);
  if (!issue) return "";
  const lines = [
    `## ${repo}#${number}`,
    `- Title: ${issue.title}`,
    `- Author: ${issue.user?.login ?? "unknown"}`,
    `- State: ${issue.state}`,
    `- Labels: ${issue.labels.map((l) => l.name).join(", ") || "none"}`,
  ];
  if (issue.pull_request) {
    const { data: pull } = await gh.get(repo, `/repos/${repo}/pulls/${number}`, PullSchema);
    const { data: files } = await gh.get(
      repo,
      `/repos/${repo}/pulls/${number}/files?per_page=100`,
      PullFile.array(),
    );
    if (pull) {
      const fork = pull.head.repo?.full_name !== repo;
      lines.push(
        `- Base: ${pull.base.ref}`,
        `- Head: ${pull.head.ref}`,
        `- From a fork: ${fork ? "yes" : "no"}`,
      );
      if (fork && actor !== gh.app.person)
        lines.push(
          "- This code comes from a fork. Do not check it out unless the person asked for it in this turn.",
        );
      lines.push(`- Changed files (${pull.changed_files ?? files?.length ?? 0}):`);
      for (const file of files ?? []) lines.push(`  - ${file.filename}`);
    }
  }
  return lines.join("\n");
}

export interface Wake {
  repo: string;
  number: number;
  from: string;
  trust: "principal" | "relay";
  key: string;
  body: string;
  origin: Omit<Origin, "repo" | "number">;
  /** A thread keeps the conversation and its GitHub comment; events without one go through the gate. */
  thread?: { url: string; quote: string; title: string };
  reason: string;
  template?: "issue" | "triage" | "conflict";
  vars?: Record<string, string>;
}

export async function wake(gh: GitHub, line: Line, w: Wake) {
  let id: string | undefined;
  if (w.thread) {
    id = threadId(w.repo, w.number);
    const previous = line.book.threads.find((t) => t.id === id);
    const thread: LinesThread = await line.book.upsert(
      {
        id,
        title: w.thread.title.slice(0, 140),
        description: `${w.from}: ${w.thread.title}`.slice(0, 400),
        notes: previous?.notes ?? "",
        status: "in_progress",
        waitingOn: "lines",
        blocked: false,
        blockedBy: [],
        source: {
          kind: "github",
          ref: w.thread.url.slice(0, 400),
          quote: w.thread.quote.slice(0, 1000),
        },
        ...(previous?.github ? { github: previous.github } : {}),
      },
      false,
      false,
    );
    id = thread.id;
  }
  gh.origins.set(w.key, { repo: w.repo, number: w.number, ...w.origin });
  // The turn can wait on the person for a long time; polling and webhooks must not wait with it.
  gh.home.background(
    line.event({
      kind: "github",
      source: w.from,
      trust: w.trust,
      dedupeKey: w.key,
      body: w.body,
      reason: w.reason,
      ...(id ? { threadId: id } : { gate: false }),
      ...(w.template ? { template: w.template } : {}),
      ...(w.vars ? { vars: w.vars } : {}),
    }),
  );
}

/** A comment on an issue or pull request that may mention the bot. */

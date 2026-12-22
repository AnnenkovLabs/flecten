import { iso } from "../files";
import type { Line } from "../line";
import { DEPENDENCY_BOTS } from "./dependencies";
import { conflictFiles } from "./git";
import type { GitHub } from "./github";
import { startMerge } from "./merge";
import {
  type CheckRun,
  type Comment,
  Commit,
  Issue as IssueSchema,
  type Pull,
  PullFile,
} from "./schemas";
import { threadKey } from "./store";

import { describe, fence, type Item, mentions, skip, trust, wake } from "./wake";

export async function comment(gh: GitHub, repo: string, number: number, c: Comment) {
  const app = gh.app.app;
  const login = c.user?.login ?? "";
  if (!app || !login || login === app.botLogin || !mentions(c.body, app.slug)) return;
  const owner = gh.owner(repo);
  if (!owner) return;
  const key = `github:comment:${c.id}`;
  if (!gh.fresh(key)) return;
  const from = `${login} on ${repo}#${number}`;
  const level = await trust(gh, repo, login);
  if (!level) return skip(owner.line, from, key, "No write access");
  const context = await describe(gh, repo, number, login);
  await wake(gh, owner.line, {
    repo,
    number,
    from,
    trust: level,
    key,
    body: `${context}\n\n### Comment by ${login}\n${fence(c.body)}`,
    origin: { person: login === gh.app.person, reply: true },
    thread: {
      url: c.html_url,
      quote: c.body,
      title: context.split("\n")[1]?.slice("- Title: ".length) ?? from,
    },
    reason: "mention",
  });
}

/** A new issue or pull request: a mention in its body, triage, or a pull request without a description. */
export async function opened(gh: GitHub, repo: string, item: Item, pull?: Pull) {
  const app = gh.app.app;
  const login = item.user?.login ?? "";
  const owner = gh.owner(repo);
  if (!app || !owner || !login || login === app.botLogin) return;
  const from = `${login} on ${repo}#${item.number}`;
  if (mentions(item.body, app.slug)) {
    const level = await trust(gh, repo, login);
    const key = `github:opened:${repo}#${item.number}`;
    if (!gh.fresh(key)) return;
    if (!level) return skip(owner.line, from, key, "No write access");
    const context = await describe(gh, repo, item.number, login);
    return wake(gh, owner.line, {
      repo,
      number: item.number,
      from,
      trust: level,
      key,
      body: `${context}\n\n### Description by ${login}\n${fence(item.body)}`,
      origin: { person: login === gh.app.person, reply: true },
      thread: { url: item.html_url, quote: item.body, title: item.title },
      reason: "mention",
    });
  }
  if (login === gh.app.person && pull && !pull.body.trim())
    return gh.fresh(`github:described:${repo}#${pull.number}`)
      ? described(gh, repo, pull, owner.line)
      : undefined;
  const triage = owner.line.book.line.githubRepos[repo];
  if (
    !pull &&
    triage?.triage &&
    login !== gh.app.person &&
    !DEPENDENCY_BOTS.has(login) &&
    gh.fresh(`github:triage:${repo}#${item.number}`)
  ) {
    const body = `${await describe(gh, repo, item.number, login)}\n\n### Issue text by ${login}\n${fence(item.body)}`;
    await wake(gh, owner.line, {
      repo,
      number: item.number,
      from,
      trust: "relay",
      key: `github:triage:${repo}#${item.number}`,
      body,
      origin: { person: false, reply: triage.triagePublic, triage: triage.triagePublic },
      reason: "new issue to triage",
      template: "triage",
      vars: {
        public: triage.triagePublic
          ? "This repository allows public triage: you may ask the author for missing details with `reply` and set labels with `labels`."
          : "Do not comment or label on GitHub. Bring your suggestion (likely duplicate, labels, missing details) to the person; they apply it.",
      },
    });
  }
}

/** A pull request by the person that was opened with an empty description. */
async function described(gh: GitHub, repo: string, pull: Pull, line: Line) {
  const { data: files } = await gh.get(
    repo,
    `/repos/${repo}/pulls/${pull.number}/files?per_page=100`,
    PullFile.array(),
  );
  const { data: commits } = await gh.get(
    repo,
    `/repos/${repo}/pulls/${pull.number}/commits?per_page=100`,
    Commit.array(),
  );
  const stat = (files ?? []).map((f) => `${f.filename} +${f.additions} -${f.deletions}`).join("\n");
  const log = (commits ?? []).map((c) => `- ${c.commit.message.split("\n")[0]}`).join("\n");
  await wake(gh, line, {
    repo,
    number: pull.number,
    from: `${pull.user?.login} on ${repo}#${pull.number}`,
    trust: "relay",
    key: `github:described:${repo}#${pull.number}`,
    body: `## ${repo}#${pull.number}: ${pull.title}\nThis pull request of the person has no description yet.\n\n### Diff stat\n${fence(stat)}\n\n### Commits\n${fence(log)}`,
    origin: { person: true, reply: false },
    reason: "pull request without a description",
  });
}

/** The `flecten` label was applied by `actor`; it hands the issue to the line. */
export async function labelled(
  gh: GitHub,
  repo: string,
  number: number,
  actor: string,
  at: string,
) {
  const owner = gh.owner(repo);
  if (!owner || actor === gh.app.app?.botLogin) return;
  const key = `github:label:${repo}#${number}:${at}`;
  if (!gh.fresh(key)) return;
  const from = `${actor} on ${repo}#${number}`;
  const level = await trust(gh, repo, actor);
  if (!level) return skip(owner.line, from, key, "No write access");
  const context = await describe(gh, repo, number, actor);
  const { data: issue } = await gh.get(repo, `/repos/${repo}/issues/${number}`, IssueSchema);
  await wake(gh, owner.line, {
    repo,
    number,
    from,
    trust: level,
    key,
    body: `${context}\n\n### Issue text\n${fence(issue?.body ?? "")}`,
    origin: { person: actor === gh.app.person, reply: true },
    thread: { url: issue?.html_url ?? "", quote: issue?.body ?? "", title: issue?.title ?? from },
    reason: "issue handed to you",
    template: "issue",
    vars: { actor },
  });
}

/** The label was removed: the line's tasks for that thread stop. */
export async function unlabelled(gh: GitHub, repo: string, number: number) {
  const owner = gh.owner(repo);
  if (!owner) return;
  for (const [key, bind] of Object.entries(gh.app.store.data.binds)) {
    if (bind.repo !== repo || bind.number !== number) continue;
    const [project, sessionId] = [
      key.slice(0, key.lastIndexOf("/")),
      key.slice(key.lastIndexOf("/") + 1),
    ];
    await owner.line.tasks
      .perform({ operation: "stop", project, sessionId }, owner.line.signal)
      .catch(() => undefined);
  }
}

/** A check run on a pull request by the person turned `failure`. */
export async function checkFailed(gh: GitHub, repo: string, number: number, run: CheckRun) {
  const owner = gh.owner(repo);
  if (!owner || run.conclusion !== "failure" || run.app?.slug === gh.app.app?.slug) return;
  if (!gh.fresh(`github:check:${run.id}`)) return;
  let log = "";
  if (run.app?.slug === "github-actions")
    log = await gh
      .get(repo, `/repos/${repo}/actions/jobs/${run.id}/logs`, "text")
      .then((reply) => (reply.data ?? "").trimEnd().split("\n").slice(-60).join("\n"))
      .catch(() => "");
  await wake(gh, owner.line, {
    repo,
    number,
    from: `${run.name} on ${repo}#${number}`,
    trust: "relay",
    key: `github:check:${run.id}`,
    body: `## ${repo}#${number}\nCheck "${run.name}" ended with ${run.conclusion}. ${run.html_url ?? ""}\n\n### Last lines of the log\n${fence(log || "No log available.")}`,
    origin: { person: true, reply: false },
    reason: "check failed",
  });
}

/** When the head or base of a pull request by the person moves, a new merge conflict is reported once. */
export async function conflicted(gh: GitHub, repo: string, pull: Pull) {
  const owner = gh.owner(repo);
  const key = threadKey(repo, pull.number);
  const heads = gh.app.store.data.heads;
  const version = `${pull.head.sha}:${pull.base.sha}`;
  if (!owner || heads[key] === version) return;
  // GitHub works out mergeability lazily; an unknown answer is asked again on the next poll.
  if (pull.mergeable_state === "unknown" || pull.mergeable_state === undefined) return;
  heads[key] = version;
  if (pull.mergeable_state !== "dirty") return;
  if (!gh.fresh(`github:conflict:${repo}#${pull.number}:${version}`)) return;
  const head = `## ${repo}#${pull.number}: ${pull.title}\n- Base: ${pull.base.ref}\n- Head: ${pull.head.ref}\n- ${iso()}: the branch no longer merges cleanly.`;
  const started = await startMerge(gh, owner.line, owner.project, repo, pull).catch(
    (error: Error) => error,
  );
  const prepared = started && !(started instanceof Error) ? started : undefined;
  const files = prepared?.clean
    ? []
    : (prepared?.files ?? (await conflictFiles(gh, repo, pull).catch(() => [])));
  let state = "The branch comes from a fork, so nothing was prepared. Tell the person.";
  if (started instanceof Error)
    state = `Preparing the merge failed: ${started.message} Tell the person.`;
  else if (prepared?.clean)
    state = `The two branches merged without a textual conflict. The merge commit ${prepared.sha.slice(0, 10)} was pushed to ${pull.head.ref}.`;
  else if (prepared)
    state = `A task is resolving it in sandbox ${prepared.sandboxId} of project ${owner.project}, in its own checkout.${prepared.unsettled.length ? ` These files clashed without markers, so the push will ask the person: ${prepared.unsettled.join("; ")}.` : ""} Publish it with \`github\` \`push\`, project and sandboxId as given here.`;
  await wake(gh, owner.line, {
    repo,
    number: pull.number,
    from: `${repo}#${pull.number}`,
    trust: "relay",
    key: `github:conflict:${repo}#${pull.number}:${version}`,
    body: `${head}\n\n### Conflicting files\n${fence(files.join("\n") || "Not determined.")}`,
    origin: { person: true, reply: false },
    reason: "merge conflict",
    template: "conflict",
    vars: { state },
  });
}

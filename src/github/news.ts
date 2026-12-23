import { z } from "zod";
import type { PullComment, PullDetail, PullThread } from "../../shared/git";
import { redact } from "../util/redact";

export const SeenSchema = z.object({
  headSha: z.string(),
  failed: z.array(z.string()),
  passing: z.boolean(),
  comments: z.record(z.string(), z.string()),
  conflict: z.boolean(),
  state: z.enum(["open", "merged", "closed"]),
});
export type Seen = z.infer<typeof SeenSchema>;

export const NewsItemSchema = z.object({
  text: z.string(),
  kind: z.enum(["check", "comment", "state"]),
  headSha: z.string().optional(),
});
export type NewsItem = z.infer<typeof NewsItemSchema>;

function oneLine(text: string) {
  return text
    .replaceAll("\r", " ")
    .replaceAll("\n", " ")
    .replaceAll("\u2028", " ")
    .replaceAll("\u2029", " ")
    .trim()
    .slice(0, 300);
}

export function collectNews(
  before: Seen | undefined,
  detail: PullDetail,
  viewer: string,
  allowed: ReadonlyMap<string, string> = new Map(),
  includeChecks = true,
) {
  const { pull, checks } = detail;
  const entries: NewsItem[] = [];
  const sameHead = before?.headSha === pull.headSha;
  const knownFailed = new Set(sameHead ? before.failed : []);
  const failed = checks.filter((check) => check.state === "failed");
  const passing =
    checks.length > 0 &&
    checks.every((check) => check.state === "passed" || check.state === "skipped");
  const sha = pull.headSha.slice(0, 7);
  const emit = (kind: NewsItem["kind"], text: string) => {
    if (before)
      entries.push({
        kind,
        text: redact(text),
        ...(kind === "check" ? { headSha: pull.headSha } : {}),
      });
  };
  if (includeChecks) {
    for (const check of failed) {
      if (!knownFailed.has(check.id))
        emit("check", `Check "${oneLine(check.name)}" failed on ${sha}.`);
      knownFailed.add(check.id);
    }
    if (passing && !(sameHead && before.passing))
      emit("check", `All ${checks.length} checks passed on ${sha}.`);
  }

  const comments = new Map(Object.entries(before?.comments ?? {}));
  const note = (entry: PullComment, format: (author: string, text: string) => string) => {
    const updatedAt = allowed.get(entry.id);
    if (!updatedAt && !entry.bot) return;
    const version = updatedAt ?? entry.createdAt;
    const previous = comments.get(entry.id);
    comments.set(entry.id, version);
    if (
      !entry.author ||
      entry.author.toLowerCase() === viewer.toLowerCase() ||
      previous === version
    )
      return;
    emit("comment", format(oneLine(entry.author), oneLine(redact(entry.body))));
  };
  const general = (author: string, text: string) => `${author} commented: "${text}"`;
  const inline =
    ({ path, line, id }: PullThread) =>
    (author: string, text: string) =>
      `${author} commented on ${oneLine(path)}:${line ?? "unknown"}: "${text}" (thread ${oneLine(id)})`;
  for (const review of detail.reviews) {
    if (review.verdict === "dismissed") continue;
    note(review, (author, text) =>
      review.verdict === "approved"
        ? `${author} approved the pull request.`
        : review.verdict === "changes_requested"
          ? `${author} requested changes: "${text}"`
          : general(author, text),
    );
  }
  for (const thread of detail.threads)
    for (const comment of thread.comments) note(comment, inline(thread));
  for (const comment of detail.comments) note(comment, general);

  const conflict = pull.merge === "conflicting";
  if (conflict && !before?.conflict)
    emit("state", `The branch conflicts with ${oneLine(pull.base)}.`);
  const ended = pull.state === "open" ? undefined : pull.state;
  if (ended && before?.state !== ended)
    emit(
      "state",
      ended === "merged" ? `Merged into ${oneLine(pull.base)}.` : "Closed without merging.",
    );
  const seen: Seen = {
    headSha: pull.headSha,
    failed: [...knownFailed],
    passing: (includeChecks && passing) || (sameHead && before.passing),
    comments: Object.fromEntries(comments),
    conflict,
    state: pull.state,
  };
  return { seen, entries, ...(ended ? { ended } : {}) };
}

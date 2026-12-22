import { z } from "zod";
import { RateLimited } from "./api";
import type { GitHub } from "./github";
import { CheckRuns, type Pull } from "./schemas";
import { fence, wake } from "./wake";

export const DEPENDENCY_BOTS = new Set(["dependabot[bot]", "renovate[bot]"]);
/** A burst of new updates is still arriving while the newest one is younger than this. */
const BURST = 10 * 60_000;
const Alert = z.object({
  number: z.number().int(),
  html_url: z.string(),
  security_advisory: z.object({ severity: z.string(), summary: z.string() }),
  dependency: z.object({ package: z.object({ name: z.string() }) }),
});
type Feed = <T>(
  repo: string,
  name: string,
  path: string,
  schema: z.ZodType<T>,
) => Promise<T | undefined>;

/** New critical and high alerts. The first poll is the baseline; no permission means no news. */
async function alerts(gh: GitHub, repo: string, feed: Feed) {
  const open = await feed(
    repo,
    "alerts",
    `/repos/${repo}/dependabot/alerts?state=open&severity=critical,high&per_page=100`,
    Alert.array(),
  ).catch((error) => {
    if (error instanceof RateLimited) throw error;
    return undefined;
  });
  if (!open) return [];
  const before = gh.app.store.data.alerts[repo];
  gh.app.store.data.alerts[repo] = open.map((a) => a.number);
  return before ? open.filter((a) => !before.includes(a.number)) : [];
}

/**
 * Dependency bots never wake a line one pull request at a time: failed checks are gathered until
 * every update has finished its checks, and arrive in one wake together with new security alerts.
 * Each failing update is named once until its checks pass again.
 * shortcut: a job that stays queued holds the others back; the daily watch still sees them.
 */
export async function dependencies(gh: GitHub, repo: string, pulls: Pull[], feed: Feed) {
  const owner = gh.owner(repo);
  if (!owner) return;
  const bots = pulls.filter((p) => DEPENDENCY_BOTS.has(p.user?.login ?? ""));
  const before = gh.app.store.data.updates[repo] ?? {};
  const state: typeof before = {};
  for (const pull of bots) {
    const known = before[pull.number];
    const runs = await feed(
      repo,
      `checks:${pull.number}`,
      `/repos/${repo}/commits/${pull.head.sha}/check-runs?per_page=100`,
      CheckRuns,
    );
    let status = known?.sha === pull.head.sha ? known.status : "pending";
    if (runs) {
      const theirs = runs.check_runs.filter((r) => r.app?.slug !== gh.app.app?.slug);
      status = theirs.some((r) => r.status !== "completed")
        ? "pending"
        : theirs.some((r) => r.conclusion === "failure" || r.conclusion === "timed_out")
          ? "failed"
          : "passed";
    }
    state[pull.number] = {
      sha: pull.head.sha,
      status,
      told: status !== "passed" && !!known?.told,
    };
  }
  gh.app.store.data.updates[repo] = state;
  const settled =
    !Object.values(state).some((s) => s.status === "pending") &&
    !bots.some((p) => p.created_at && Date.now() - Date.parse(p.created_at) < BURST);
  const failed = settled
    ? bots.filter((p) => state[p.number]?.status === "failed" && !state[p.number]?.told)
    : [];
  const found = await alerts(gh, repo, feed);
  if (!failed.length && !found.length) return;
  for (const pull of failed) {
    const item = state[pull.number];
    if (item) item.told = true;
  }
  const key = `github:dependencies:${repo}:${found.map((a) => a.number).join(",")}:${failed.map((p) => `${p.number}@${p.head.sha.slice(0, 7)}`).join(",")}`;
  if (!gh.fresh(key)) return;
  const sections = [`## Dependency news in ${repo}`];
  if (found.length)
    sections.push(
      "### New security alerts",
      fence(
        found
          .map(
            (a) =>
              `- Alert ${a.number} (${a.security_advisory.severity}) in ${a.dependency.package.name}: ${a.security_advisory.summary} ${a.html_url}`,
          )
          .join("\n"),
      ),
    );
  if (failed.length)
    sections.push(
      "### Updates whose checks fail",
      fence(failed.map((p) => `- #${p.number} ${p.title} ${p.html_url}`).join("\n")),
    );
  await wake(gh, owner.line, {
    repo,
    number: failed[0]?.number ?? 0,
    from: `Dependency updates on ${repo}`,
    trust: "relay",
    key,
    body: sections.join("\n\n"),
    origin: { person: false, reply: false },
    reason: found.length ? "security alert" : "dependency update failed",
  });
}

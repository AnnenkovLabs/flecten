import { z } from "zod";
import { redact } from "../util/redact";
import { GitHubFailure, type GitHubRepo, rest, restText } from "./api";
import { readPullSnapshot } from "./read";
import { checkRunIds } from "./write";

const jobs = z.object({
  jobs: z.array(
    z.object({
      id: z.number().int().positive(),
      check_run_url: z.url(),
      conclusion: z.string().nullable(),
    }),
  ),
});
const failed = new Set(["failure", "timed_out", "cancelled", "startup_failure", "stale"]);

function removeTimestamp(line: string): string {
  const space = line.indexOf(" ");
  return space > 0 && z.iso.datetime().safeParse(line.slice(0, space)).success
    ? line.slice(space + 1)
    : line;
}

export async function failedLogs(
  repo: GitHubRepo,
  number: number,
  check?: string,
  lines = 200,
  signal?: AbortSignal,
) {
  const timeout = AbortSignal.timeout(120_000);
  signal = signal ? AbortSignal.any([signal, timeout]) : timeout;
  const snapshot = await readPullSnapshot(repo, number, signal);
  const checks = snapshot.detail.checks.filter(
    (entry) => entry.state === "failed" && (!check || entry.name === check || entry.id === check),
  );
  const actions = new Map(
    checks.flatMap((entry) => {
      const workflow = snapshot.workflows.get(entry.id);
      return workflow ? [[entry.id, workflow] as const] : [];
    }),
  );
  const ids = await checkRunIds(
    repo,
    snapshot.detail.pull.headSha,
    new Set(actions.keys()),
    signal,
  );
  const jobsByWorkflow = new Map<string, Map<number, number>>();
  let output = "";
  for (const entry of checks) {
    const workflow = actions.get(entry.id);
    let log: string | undefined;
    if (workflow) {
      const path = `repos/${workflow.repo}/actions/runs/${workflow.id}/jobs`;
      let jobIds = jobsByWorkflow.get(path);
      if (!jobIds) {
        jobIds = new Map();
        jobsByWorkflow.set(path, jobIds);
        for (let page = 1; ; page++) {
          const response = await rest(
            repo.cwd,
            repo.host,
            "GET",
            `${path}?per_page=100&page=${page}`,
            undefined,
            jobs,
            signal,
          );
          for (const job of response.jobs) {
            if (job.conclusion && failed.has(job.conclusion))
              jobIds.set(Number(new URL(job.check_run_url).pathname.split("/").at(-1)), job.id);
          }
          if (response.jobs.length < 100) break;
        }
      }
      const job = jobIds.get(ids.get(entry.id) ?? 0);
      if (job) {
        try {
          const raw = await restText(
            repo,
            `repos/${workflow.repo}/actions/jobs/${job}/logs`,
            signal,
            lines,
          );
          log = raw.trimEnd().split("\n").slice(-lines).map(removeTimestamp).join("\n");
        } catch (error) {
          if (!(error instanceof GitHubFailure) || !["not_found", "forbidden"].includes(error.kind))
            throw error;
        }
      }
    }
    output += redact(
      `## ${entry.name}\n\n${
        log || [entry.description, entry.url].filter(Boolean).join("\n") || "No log is available."
      }\n\n`,
    );
    if (output.length >= 40_000) break;
  }
  return {
    output: output.slice(0, 40_000).trimEnd() || "No failed checks.",
    url: snapshot.detail.pull.url,
  };
}

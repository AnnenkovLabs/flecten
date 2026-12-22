import { z } from "zod";
import type { GitHub } from "./github";
import { explain } from "./permissions";
import { fence } from "./wake";

export const ALERT_KINDS = ["dependabot", "code_scanning", "secret_scanning"] as const;
export type AlertKind = (typeof ALERT_KINDS)[number];
export const ALERT_PATHS: Record<AlertKind, string> = {
  dependabot: "dependabot/alerts",
  code_scanning: "code-scanning/alerts",
  secret_scanning: "secret-scanning/alerts",
};

const Base = z.object({ number: z.number().int(), html_url: z.string() });
const Dependabot = Base.extend({
  dependency: z.object({
    package: z.object({ name: z.string(), ecosystem: z.string() }),
    manifest_path: z.string().nullish(),
    scope: z.string().nullish(),
  }),
  security_advisory: z.object({ ghsa_id: z.string(), summary: z.string(), severity: z.string() }),
  security_vulnerability: z.object({
    vulnerable_version_range: z.string(),
    first_patched_version: z.object({ identifier: z.string() }).nullish(),
  }),
});
const Code = Base.extend({
  rule: z.object({
    description: z.string().nullish(),
    severity: z.string().nullish(),
    security_severity_level: z.string().nullish(),
  }),
  tool: z.object({ name: z.string() }),
  most_recent_instance: z.object({
    message: z.object({ text: z.string() }).nullish(),
    location: z.object({ path: z.string().nullish(), start_line: z.number().nullish() }).nullish(),
  }),
});
/** The secret itself is not part of the schema, so it is dropped at the boundary. */
const Secret = Base.extend({
  secret_type: z.string(),
  secret_type_display_name: z.string().nullish(),
  validity: z.string().nullish(),
  publicly_leaked: z.boolean().nullish(),
});
const Locations = z.array(
  z.object({
    type: z.string(),
    details: z.object({
      path: z.string().nullish(),
      start_line: z.number().nullish(),
      commit_sha: z.string().nullish(),
      issue_title_url: z.string().nullish(),
      issue_comment_url: z.string().nullish(),
      pull_request_comment_url: z.string().nullish(),
    }),
  }),
);

async function dependabot(gh: GitHub, repo: string, path: string) {
  const { data } = await gh.get(repo, path, Dependabot.array());
  return (data ?? []).map((a) => {
    const fix = a.security_vulnerability.first_patched_version?.identifier;
    return `- ${a.number}: ${a.security_advisory.severity}, ${a.dependency.package.ecosystem} ${a.dependency.package.name} ${a.security_vulnerability.vulnerable_version_range} (${a.dependency.scope ?? "unknown"} scope, ${a.dependency.manifest_path ?? "unknown manifest"}), ${fix ? `fixed in ${fix}` : "no fixed version"}. ${a.security_advisory.ghsa_id}: ${a.security_advisory.summary} ${a.html_url}`;
  });
}
async function codeScanning(gh: GitHub, repo: string, path: string) {
  const { data } = await gh.get(repo, path, Code.array());
  return (data ?? []).map((a) => {
    const at = a.most_recent_instance.location;
    return `- ${a.number}: ${a.rule.security_severity_level ?? a.rule.severity ?? "unrated"}, ${a.tool.name} at ${at?.path ?? "?"}:${at?.start_line ?? "?"}. ${a.rule.description ?? ""} ${a.most_recent_instance.message?.text ?? ""} ${a.html_url}`;
  });
}
async function secretScanning(gh: GitHub, repo: string, path: string) {
  const { data } = await gh.get(repo, `${path}&hide_secret=true`, Secret.array());
  const lines: string[] = [];
  for (const a of data ?? []) {
    const found = await gh.get(
      repo,
      `/repos/${repo}/secret-scanning/alerts/${a.number}/locations?per_page=20`,
      Locations,
    );
    const where = (found.data ?? []).map(({ type, details: d }) =>
      d.path
        ? `${d.path}:${d.start_line ?? "?"} in ${d.commit_sha?.slice(0, 10) ?? "?"}`
        : (d.issue_title_url ?? d.issue_comment_url ?? d.pull_request_comment_url ?? type),
    );
    lines.push(
      `- ${a.number}: ${a.secret_type_display_name ?? a.secret_type}, validity ${a.validity ?? "unknown"}${a.publicly_leaked ? ", publicly leaked" : ""}. Found: ${where.join("; ") || "not reported"}. ${a.html_url}`,
    );
  }
  return lines;
}

const READERS = { dependabot, code_scanning: codeScanning, secret_scanning: secretScanning };

/** Open security alerts. One kind that cannot be read does not hide the others. */
export async function alerts(gh: GitHub, repo: string, kind?: AlertKind) {
  const sections = [];
  for (const name of kind ? [kind] : ALERT_KINDS) {
    const path = `/repos/${repo}/${ALERT_PATHS[name]}?state=open&per_page=100`;
    const body = await READERS[name](gh, repo, path).then(
      (lines) => (lines.length ? fence(lines.join("\n")) : "None open."),
      (error) => explain(gh, repo, error).message,
    );
    sections.push(`## ${name}\n${body}`);
  }
  return sections.join("\n\n");
}

import { z } from "zod";
import { type ContextReference, ContextReferenceSchema } from "../core/context-reference";
import { access, rest } from "../github/api";
import { redact } from "../util/redact";

const PullRequestSchema = z.object({
  number: z.number().int().positive(),
  title: z.string(),
  body: z.string().nullable(),
  state: z.string(),
  html_url: z.url(),
  user: z.object({ login: z.string() }),
  base: z.object({ ref: z.string() }),
  head: z.object({ ref: z.string() }),
});

export function pullRequestParts(raw: string): {
  owner: string;
  repository: string;
  number: number;
} {
  const url = new URL(raw);
  const [owner, repository, kind, id, extra] = url.pathname.split("/").filter(Boolean);
  const number = Number(id);
  if (
    url.protocol !== "https:" ||
    url.hostname !== "github.com" ||
    url.username ||
    url.password ||
    !owner ||
    !repository ||
    kind !== "pull" ||
    extra ||
    !Number.isSafeInteger(number) ||
    number <= 0
  )
    throw new Error("Enter a GitHub PR URL: https://github.com/owner/repo/pull/123");
  return { owner, repository, number };
}

async function boundedBody(response: Response, limit: number): Promise<string> {
  if (!response.ok) throw new Error(`GitHub returned HTTP ${response.status}. Check PR access.`);
  const reader = response.body?.getReader();
  if (!reader) return "";
  const decoder = new TextDecoder();
  let output = "";
  let bytes = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) return output + decoder.decode();
      bytes += next.value.byteLength;
      if (bytes > limit) throw new Error("Pull request context exceeds the size limit.");
      output += decoder.decode(next.value, { stream: true });
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

export async function pullRequestContext(
  raw: string,
  cwd = process.cwd(),
): Promise<ContextReference> {
  const { owner, repository, number } = pullRequestParts(raw);
  const host = "github.com";
  const repo = `${owner}/${repository}`;
  const path = `repos/${encodeURIComponent(owner)}/${encodeURIComponent(repository)}/pulls/${number}`;
  const authenticated = (await access({ cwd, host, repo }, true)) === "ready";
  const pr = authenticated
    ? await rest(cwd, host, "GET", path, undefined, PullRequestSchema)
    : await publicPull(path);
  return ContextReferenceSchema.parse({
    kind: "pull-request",
    source: redact(pr.html_url),
    label: redact(`${repo} #${pr.number}: ${pr.title}`),
    text: redact(
      `Author: ${pr.user.login}\nState: ${pr.state}\nBase: ${pr.base.ref}\nHead: ${pr.head.ref}\n\n${(pr.body ?? "").slice(0, 50_000)}`,
    ),
  });
}

async function publicPull(path: string) {
  const response = await fetch(`https://api.github.com/${path}`, {
    headers: { Accept: "application/vnd.github+json", "User-Agent": "Flecten" },
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
  });
  return PullRequestSchema.parse(JSON.parse(await boundedBody(response, 250_000)));
}

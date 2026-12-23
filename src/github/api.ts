import { z } from "zod";
import type { GitHubAccess } from "../../shared/git";
import { run } from "../git/exec";
import { redact } from "../util/redact";

export interface GitHubRepo {
  cwd: string;
  host: string;
  repo: string;
  /** Repository of the local branch when the pull request targets an upstream fork parent. */
  headRepo?: string;
}

export class GitHubFailure extends Error {
  constructor(
    readonly kind: "auth" | "not_found" | "forbidden" | "rate" | "network" | "invalid",
    message: string,
  ) {
    super(redact(message.trim()).slice(0, 400));
    this.name = "GitHubFailure";
  }
}

const errors = z.array(z.object({ type: z.string().optional(), message: z.string() }));
const envelope = z.object({ data: z.unknown().optional(), errors: errors.optional() });
const restError = z.object({
  message: z.string(),
  errors: z.array(z.union([z.string(), z.object({ message: z.string().optional() })])).optional(),
});

function json(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return undefined;
  }
}

function response(output: string) {
  const lineEnd = output.indexOf("\n");
  if (lineEnd < 0 || !output.startsWith("HTTP/"))
    return { status: 0, headers: new Headers(), body: output };
  const status = Number(output.slice(0, lineEnd).split(" ")[1]);
  const headers = new Headers();
  let start = lineEnd + 1;
  for (;;) {
    const end = output.indexOf("\n", start);
    if (end < 0) return { status, headers, body: "" };
    const line = output.slice(start, end).trimEnd();
    if (!line) return { status, headers, body: output.slice(end + 1) };
    const colon = line.indexOf(":");
    if (colon > 0) headers.append(line.slice(0, colon), line.slice(colon + 1).trim());
    start = end + 1;
  }
}

function failureKind(status: number, headers: Headers, types: (string | undefined)[]) {
  if (
    status === 429 ||
    (status === 403 &&
      (headers.get("x-ratelimit-remaining") === "0" || headers.has("retry-after"))) ||
    types.includes("RATE_LIMITED")
  )
    return "rate";
  if (status === 401 || types.includes("UNAUTHORIZED") || types.includes("AUTHENTICATION_REQUIRED"))
    return "auth";
  if (status === 404 || types.includes("NOT_FOUND")) return "not_found";
  if (status === 403 || types.includes("FORBIDDEN") || types.includes("INSUFFICIENT_SCOPES"))
    return "forbidden";
  return status === 0 || status >= 500 ? "network" : "invalid";
}

function validate<T>(schema: z.ZodType<T>, value: unknown): T {
  const parsed = schema.safeParse(value);
  if (!parsed.success)
    throw new GitHubFailure("invalid", "GitHub returned an unexpected response.");
  return parsed.data;
}

async function request(
  cwd: string,
  args: string[],
  input: unknown,
  signal?: AbortSignal,
  onLine?: (line: string) => void,
) {
  const result = await run("gh", cwd, [...args, "--include", "--input", "-"], {
    timeoutMs: 30_000,
    ...(signal ? { signal } : {}),
    ...(input === undefined ? {} : { input: JSON.stringify(input) }),
    ...(onLine ? { onLine } : {}),
  });
  signal?.throwIfAborted();
  const { status, headers, body } = response(result.stdout);
  const raw = json(body);
  if (!result.ok || status >= 400) {
    const graph = envelope.safeParse(raw);
    const entries = graph.success ? (graph.data.errors ?? []) : [];
    const rest = restError.safeParse(raw);
    const details =
      rest.success && status === 422
        ? rest.data.errors?.map((error) => (typeof error === "string" ? error : error.message))
        : [];
    const message = entries.length
      ? entries.map((item) => item.message).join("\n")
      : rest.success
        ? [rest.data.message, ...(details ?? [])].filter(Boolean).join("\n")
        : result.stderr || body || "GitHub request failed.";
    throw new GitHubFailure(
      failureKind(
        status,
        headers,
        entries.map((error) => error.type),
      ),
      message,
    );
  }
  if (result.truncated && !onLine)
    throw new GitHubFailure("invalid", "GitHub response exceeds the size limit.");
  return {
    raw,
    body,
    headers,
    headerLines: status ? [...headers].length + 1 : 0,
    truncated: result.truncated,
  };
}

export async function graphql<T>(
  cwd: string,
  host: string,
  query: string,
  variables: Record<string, unknown>,
  schema: z.ZodType<T>,
  signal?: AbortSignal,
): Promise<T> {
  const { raw, headers } = await request(
    cwd,
    ["api", "graphql", "--hostname", host],
    { query, variables },
    signal,
  );
  const { data, errors } = validate(envelope, raw);
  if (errors?.length) {
    throw new GitHubFailure(
      failureKind(
        200,
        headers,
        errors.map((error) => error.type),
      ),
      errors.map((error) => error.message).join("\n"),
    );
  }
  return validate(schema, data);
}

export async function rest<T>(
  cwd: string,
  host: string,
  method: string,
  path: string,
  body: unknown,
  schema: z.ZodType<T>,
  signal?: AbortSignal,
): Promise<T> {
  const result = await request(
    cwd,
    ["api", "--hostname", host, "--method", method, path],
    body,
    signal,
  );
  return validate(schema, result.body ? result.raw : null);
}

export async function restText(repo: GitHubRepo, path: string, signal?: AbortSignal, tail = 0) {
  const lines: { number: number; text: string }[] = [];
  let number = 0;
  const onLine =
    tail > 0
      ? (line: string) => {
          lines.push({ number: ++number, text: line.slice(-40_000) });
          if (lines.length > tail) lines.shift();
        }
      : undefined;
  const result = await request(
    repo.cwd,
    ["api", "--hostname", repo.host, "--method", "GET", path],
    undefined,
    signal,
    onLine,
  );
  return validate(
    z.string(),
    result.truncated
      ? lines
          .filter((line) => line.number > result.headerLines)
          .map((line) => line.text)
          .join("\n")
      : result.body,
  );
}

const authorization = new Map<string, { expires: number; result: Promise<GitHubAccess> }>();

export function access(
  remote: { host: string; repo: string; cwd?: string } | null,
  hasRemote: boolean,
  signal?: AbortSignal,
): Promise<GitHubAccess> {
  if (!remote) return Promise.resolve(hasRemote ? "other_host" : "no_remote");
  const { host, cwd = process.cwd() } = remote;
  const key = JSON.stringify([host, process.env.PATH, process.env.GH_CONFIG_DIR]);
  const cached = authorization.get(key);
  if (cached && cached.expires > Date.now()) return cached.result;
  const entry = {
    expires: Date.now() + 30_000,
    result: run("gh", cwd, ["auth", "status", "--hostname", host], { timeoutMs: 30_000 }).then(
      (result): GitHubAccess => {
        const value = result.missing
          ? "no_gh"
          : result.ok
            ? "ready"
            : host === "github.com"
              ? "signed_out"
              : "other_host";
        entry.expires = Date.now() + (value === "ready" ? 60_000 : 5_000);
        return value;
      },
    ),
  };
  authorization.set(key, entry);
  return entry.result.then((result) => {
    signal?.throwIfAborted();
    return result;
  });
}

export function repoVariables({ repo }: GitHubRepo) {
  const [owner, name] = repo.split("/");
  return { owner, name };
}

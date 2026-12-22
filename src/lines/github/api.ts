import { z } from "zod";
import { productEnv } from "../../../shared/environment.cjs";
import { redact, registerRedactionSecret } from "../../util/redact";

const TIMEOUT = 20_000;

export class GitHubError extends Error {
  constructor(
    readonly status: number,
    message: string,
    /** The permissions the endpoint takes, as GitHub names them on a refusal. */
    readonly accepted?: string,
  ) {
    super(message);
  }
}
/** GitHub asked us to wait; `until` is an epoch time. */
export class RateLimited extends GitHubError {
  constructor(readonly until: number) {
    super(429, "GitHub is limiting requests. Try again in a few minutes.");
  }
}

export interface Call {
  body?: unknown;
  etag?: string | undefined;
  accept?: string;
  signal?: AbortSignal | undefined;
}
export interface Reply<T> {
  status: number;
  data: T | undefined;
  etag: string | undefined;
}

export const apiBase = () => productEnv("GITHUB_API") ?? "https://api.github.com";

/** One request: schema-checked, 20 s deadline, conditional when an ETag is given, rate limits respected. */
export class Api {
  /** No request goes out before this time. */
  pausedUntil = 0;

  send(
    method: string,
    path: string,
    token: string,
    schema: "text",
    call?: Call,
  ): Promise<Reply<string>>;
  send<T>(
    method: string,
    path: string,
    token: string,
    schema: z.ZodType<T>,
    call?: Call,
  ): Promise<Reply<T>>;
  async send(
    method: string,
    path: string,
    token: string,
    schema: z.ZodType | "text",
    call: Call = {},
  ): Promise<Reply<unknown>> {
    if (Date.now() < this.pausedUntil) throw new RateLimited(this.pausedUntil);
    const response = await fetch(apiBase() + path, {
      method,
      headers: {
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
        Accept: call.accept ?? "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "Flecten",
        ...(call.body === undefined ? {} : { "Content-Type": "application/json" }),
        ...(call.etag ? { "If-None-Match": call.etag } : {}),
      },
      ...(call.body === undefined ? {} : { body: JSON.stringify(call.body) }),
      signal: AbortSignal.any([
        ...(call.signal ? [call.signal] : []),
        AbortSignal.timeout(TIMEOUT),
      ]),
    });
    const remaining = response.headers.get("x-ratelimit-remaining");
    const reset = Number(response.headers.get("x-ratelimit-reset")) * 1000;
    const wait = Number(response.headers.get("retry-after")) * 1000;
    if (response.status === 403 || response.status === 429) {
      if (wait > 0 || remaining === "0" || response.status === 429) {
        this.pausedUntil = Math.max(
          wait > 0 ? Date.now() + wait : 0,
          remaining === "0" ? reset : 0,
        );
        throw new RateLimited(this.pausedUntil || Date.now() + 60_000);
      }
    } else if (remaining === "0" && reset > Date.now()) this.pausedUntil = reset;
    const etag = response.headers.get("etag") ?? undefined;
    if (response.status === 304) return { status: 304, data: undefined, etag };
    if (!response.ok) {
      const said = z
        .object({ message: z.string() })
        .safeParse(await response.json().catch(() => undefined));
      throw new GitHubError(
        response.status,
        redact(
          `GitHub answered ${response.status} to ${method} ${path.split("?")[0]}.${said.success ? ` ${said.data.message.slice(0, 300)}` : ""}`,
        ),
        response.headers.get("x-accepted-github-permissions") ?? undefined,
      );
    }
    if (response.status === 204) return { status: 204, data: undefined, etag };
    const data = schema === "text" ? await response.text() : schema.parse(await response.json());
    return { status: response.status, data, etag };
  }
}

const sessions = new Map<number, { token: string; until: number; forget: () => void }>();

export function forgetToken(id: number) {
  sessions.get(id)?.forget();
  sessions.delete(id);
}

/** An installation token is kept in memory until five minutes before it expires. */
export function cached(id: number) {
  const item = sessions.get(id);
  return item && item.until - 5 * 60_000 > Date.now() ? item.token : undefined;
}
export function remember(id: number, token: string, expires: string) {
  sessions.get(id)?.forget();
  sessions.set(id, { token, until: Date.parse(expires), forget: registerRedactionSecret(token) });
}
export function forgetTokens() {
  for (const item of sessions.values()) item.forget();
  sessions.clear();
}

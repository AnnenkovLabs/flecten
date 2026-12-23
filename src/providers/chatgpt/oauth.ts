import { createHash, randomBytes } from "node:crypto";
import { z } from "zod";
import { HarnessError } from "../../errors";
import { redact } from "../../util/redact";
import { TransportError } from "../transport";
import type { StoredAccount } from "./store";

const CLIENT_ID = "app_EMoamEEZ73f0CkXaXp7hrann";
/** The redirect addresses registered for this client. */
const PORTS = [1455, 1457];
const LOGIN_TIMEOUT_MS = 5 * 60_000;
const EXCHANGE_TIMEOUT_MS = 15_000;
const REFRESH_TIMEOUT_MS = 10_000;
const PERMANENT = new Set([
  "refresh_token_expired",
  "refresh_token_reused",
  "refresh_token_invalidated",
  "invalid_grant",
]);

const Token = z.string().min(1).max(65_536);
const Exchange = z.object({ id_token: Token, access_token: Token, refresh_token: Token });
const Refresh = z.object({
  id_token: Token.optional(),
  access_token: Token.optional(),
  refresh_token: Token.optional(),
});
const Failure = z.object({
  error: z.union([z.string(), z.object({ code: z.string().optional() })]).optional(),
  code: z.string().optional(),
});
const Claims = z.object({
  email: z.string().optional(),
  exp: z.number().optional(),
  "https://api.openai.com/profile": z.object({ email: z.string().optional() }).optional(),
  "https://api.openai.com/auth": z
    .object({
      chatgpt_account_id: z.string().min(1),
      chatgpt_plan_type: z.string().optional(),
      chatgpt_user_id: z.string().optional(),
      user_id: z.string().optional(),
    })
    .optional(),
});

/** Reads a token's payload. The signature is not checked: the token came straight from the issuer. */
function claims(token: string): z.infer<typeof Claims> {
  try {
    const payload = Buffer.from(token.split(".")[1] ?? "", "base64url").toString("utf8");
    return Claims.parse(JSON.parse(payload));
  } catch {
    // Never thrown: a renewal must still store its rotated token.
    return {};
  }
}

function expiresAt(accessToken: string): number {
  const exp = claims(accessToken).exp;
  return exp === undefined ? Date.now() + 3_600_000 : exp * 1_000;
}

function identity(idToken: string) {
  const parsed = claims(idToken);
  const auth = parsed["https://api.openai.com/auth"];
  if (!auth) return undefined;
  return {
    id: `${auth.chatgpt_account_id}:${auth.chatgpt_user_id ?? auth.user_id ?? ""}`,
    accountId: auth.chatgpt_account_id,
    email: parsed.email ?? parsed["https://api.openai.com/profile"]?.email ?? "",
    plan: auth.chatgpt_plan_type ?? "",
  };
}

async function exchange(
  authBase: string,
  body: Record<string, string>,
  signal: AbortSignal,
): Promise<StoredAccount> {
  const response = await fetch(`${authBase}/oauth/token`, {
    method: "POST",
    body: new URLSearchParams({
      grant_type: "authorization_code",
      client_id: CLIENT_ID,
      ...body,
    }),
    redirect: "error",
    signal: AbortSignal.any([signal, AbortSignal.timeout(EXCHANGE_TIMEOUT_MS)]),
  });
  if (!response.ok) {
    throw new HarnessError("provider_failed", `ChatGPT refused the sign-in (${response.status}).`);
  }
  const tokens = Exchange.parse(await response.json());
  const who = identity(tokens.id_token);
  if (!who) throw new HarnessError("provider_failed", "This sign-in has no ChatGPT account.");
  return {
    ...who,
    accessToken: tokens.access_token,
    refreshToken: tokens.refresh_token,
    expiresAt: expiresAt(tokens.access_token),
  };
}

export type RefreshReply =
  | { ok: true; tokens: Partial<StoredAccount> }
  | { ok: false; code: string | undefined };

/** A refusal that will not heal is returned; anything that may pass later is thrown. */
export async function refreshTokens(authBase: string, refreshToken: string): Promise<RefreshReply> {
  const response = await fetch(`${authBase}/oauth/token`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      grant_type: "refresh_token",
      client_id: CLIENT_ID,
      refresh_token: refreshToken,
    }),
    redirect: "error",
    signal: AbortSignal.timeout(REFRESH_TIMEOUT_MS),
  }).catch((cause: unknown) => {
    throw new TransportError("Could not reach ChatGPT to renew the sign-in.", {
      reason: "network",
      retryable: true,
      cause,
    });
  });
  if (!response.ok) {
    const body = Failure.safeParse(await response.json().catch(() => ({}))).data;
    const error = body?.error;
    const code = typeof error === "string" ? error : (error?.code ?? body?.code);
    if (response.status === 401 || (code && PERMANENT.has(code))) return { ok: false, code };
    throw new TransportError(`ChatGPT could not renew the sign-in (${response.status}).`, {
      reason: "http",
      status: response.status,
      retryable: true,
    });
  }
  const tokens = Refresh.parse(await response.json());
  const who = tokens.id_token ? identity(tokens.id_token) : undefined;
  return {
    ok: true,
    tokens: {
      ...(who ? { email: who.email, plan: who.plan } : {}),
      ...(tokens.refresh_token ? { refreshToken: tokens.refresh_token } : {}),
      ...(tokens.access_token
        ? { accessToken: tokens.access_token, expiresAt: expiresAt(tokens.access_token) }
        : {}),
    },
  };
}

function listen(fetch: (request: Request) => Promise<Response>) {
  for (const port of PORTS) {
    try {
      return Bun.serve({ hostname: "127.0.0.1", port, fetch });
    } catch {}
  }
  throw new HarnessError(
    "provider_failed",
    `Sign-in needs local port ${PORTS.join(" or ")}, and both are in use. Close the program using them and try again.`,
  );
}

export interface LoginFlow {
  url: string;
  cancel(): void;
}

/** One browser sign-in with PKCE. `finished` is not called after `cancel`. */
export function startLogin(
  authBase: string,
  complete: (account: StoredAccount, signal: AbortSignal) => Promise<void>,
  finished: (error?: string) => void,
): LoginFlow {
  const verifier = randomBytes(64).toString("base64url");
  let state = randomBytes(32).toString("base64url");
  let redirect = "";
  let timer: ReturnType<typeof setTimeout> | undefined;
  const controller = new AbortController();
  const settle = (error?: unknown): void => {
    if (controller.signal.aborted) return;
    if (error === undefined) finished();
    else finished(redact(error instanceof Error ? error.message : String(error)));
  };

  const server = listen(async (request) => {
    const url = new URL(request.url);
    if (url.pathname !== "/auth/callback") return new Response("Not found", { status: 404 });
    if (!state || url.searchParams.get("state") !== state) {
      return new Response("Invalid OAuth state", { status: 400 });
    }
    state = "";
    clearTimeout(timer);
    try {
      const code = url.searchParams.get("code");
      if (!code || url.searchParams.has("error")) {
        throw new Error(
          url.searchParams.get("error_description") ??
            url.searchParams.get("error") ??
            "Sign-in was declined.",
        );
      }
      const account = await exchange(
        authBase,
        { code, redirect_uri: redirect, code_verifier: verifier },
        controller.signal,
      );
      void complete(account, controller.signal).then(() => settle(), settle);
      return new Response("Sign-in complete. You may close this tab and return to Flecten.");
    } catch (error) {
      settle(error);
      return new Response("Sign-in failed. Return to Flecten and try again.", { status: 400 });
    } finally {
      // Stopped after the answer has left.
      setTimeout(() => server.stop(true), 50).unref?.();
    }
  });
  redirect = `http://127.0.0.1:${server.port}/auth/callback`;

  const cancel = (): void => {
    controller.abort();
    clearTimeout(timer);
    state = "";
    server.stop(true);
  };
  timer = setTimeout(() => {
    settle(new Error("Sign-in timed out. Try again."));
    cancel();
  }, LOGIN_TIMEOUT_MS);
  timer.unref?.();

  const url = new URL(`${authBase}/oauth/authorize`);
  url.search = new URLSearchParams({
    response_type: "code",
    client_id: CLIENT_ID,
    redirect_uri: redirect,
    scope: "openid profile email offline_access",
    code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    code_challenge_method: "S256",
    state,
    id_token_add_organizations: "true",
    codex_cli_simplified_flow: "true",
    originator: "flecten",
    // Asks again, so that a second account can be chosen.
    prompt: "login",
  }).toString();
  return { url: url.href, cancel };
}

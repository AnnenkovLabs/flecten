import { HarnessError } from "../../errors";
import type { LimitKind } from "../limit-windows";
import { createOpenAiResponses } from "../openai-responses";
import { StreamError } from "../sse";
import { TransportError } from "../transport";
import type { ModelEvent, ModelRequest, OnRateLimit, ProviderRuntime } from "../types";
import { accountHeaders } from "./account";
import { chatGptPool, SIGN_IN_MESSAGE } from "./pool";
import type { StoredAccount } from "./store";

/** Usage headers go to the pool only: with credits an account goes past 100% and still answers. */
function observed(base: ProviderRuntime, id: string): NonNullable<ProviderRuntime["fetch"]> {
  return async (input, init) => {
    const response = await (base.fetch ?? fetch)(input, { ...init, redirect: "error" });
    chatGptPool.observe(id, response.headers);
    if (!response.ok) return response;
    const headers = new Headers(response.headers);
    for (const name of [...headers.keys()]) {
      if (name.startsWith("x-codex-")) headers.delete(name);
    }
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  };
}

function accountRuntime(base: ProviderRuntime, account: StoredAccount): ProviderRuntime {
  return {
    ...base,
    providerId: `${base.providerId}:${account.id}`,
    baseUrl: chatGptPool.codexUrl(),
    apiKey: account.accessToken,
    account: account.id,
    headers: accountHeaders(account),
    fetch: observed(base, account.id),
  };
}

function failureOf(error: unknown): {
  status?: number | undefined;
  limit?: { kind: LimitKind; resetAt: number | undefined } | undefined;
} {
  if (!(error instanceof TransportError || error instanceof StreamError)) return {};
  const kind = error.limitKind;
  const usage = kind === "five_hour" || kind === "weekly" || kind === "billing";
  // 402 and 403 refuse this request without saying when the account is free again.
  const refused = error.status === 402 || error.status === 403;
  return {
    status: error.status,
    limit: usage && !refused ? { kind, resetAt: error.resetAt } : undefined,
  };
}

/** What to report when no account can take the request. */
function exhausted(failure: unknown): unknown {
  const soonest = chatGptPool.soonestReset();
  if (!soonest) return failure ?? new HarnessError("invalid_input", SIGN_IN_MESSAGE);
  return new TransportError("Every ChatGPT account reached its usage limit.", {
    reason: "http",
    status: 429,
    limitKind: soonest.kind,
    resetAt: soonest.until,
    retryAfterMs: Math.max(0, soonest.until - Date.now()),
    cause: failure,
    // Without an earlier failure nothing left this computer.
    ...(failure === undefined ? { requested: false } : {}),
  });
}

/**
 * The Responses adapter on the active account. A request that has produced nothing yet moves
 * to another account on its own, so the chat never sees the dead one.
 */
export async function* chatGptStream(
  base: ProviderRuntime,
  request: ModelRequest,
  signal: AbortSignal,
  onRateLimit?: OnRateLimit,
): AsyncGenerator<ModelEvent> {
  const refused = new Set<string>();
  const renewed = new Set<string>();
  let failure: unknown;
  let output = false;
  for (;;) {
    signal.throwIfAborted();
    const account = await chatGptPool.lease(refused);
    if (!account) throw exhausted(failure);
    const adapter = createOpenAiResponses(accountRuntime(base, account));
    try {
      for await (const event of adapter.stream(request, signal, onRateLimit)) {
        if (event.type !== "response" && event.type !== "usage") output = true;
        yield event;
      }
      return;
    } catch (error) {
      if (signal.aborted) throw error;
      failure = error;
      const { status, limit } = failureOf(error);
      if (limit) {
        chatGptPool.limit(account.id, limit.resetAt, limit.kind);
        refused.add(account.id);
        if (!output) continue;
        // Part of the answer is out: the turn restarts, and starts on the next account.
        if (!(await chatGptPool.lease(refused))) throw error;
        throw new StreamError(
          "ChatGPT usage limit reached; continuing on another account.",
          "network",
          { cause: error },
        );
      }
      if (output) throw error;
      if (status === 401 && !renewed.has(account.id)) {
        renewed.add(account.id);
        await chatGptPool.refresh(account);
      } else if (status === 401 || status === 402 || status === 403) {
        chatGptPool.rest(account.id);
        refused.add(account.id);
      } else throw error;
    }
  }
}

import type { ChatGptAccount } from "../../../shared/chatgpt";
import { CLIENT_USER_AGENT } from "../compat";
import type { AccountLimit } from "./limits";
import type { StoredAccount } from "./store";

export function accountHeaders(account: StoredAccount): Record<string, string> {
  return {
    authorization: `Bearer ${account.accessToken}`,
    "chatgpt-account-id": account.accountId,
    originator: "flecten",
    "user-agent": CLIENT_USER_AGENT,
  };
}

/** What the settings and the sidebar may know about an account: never a token. */
export function accountView(account: StoredAccount, limit?: AccountLimit): ChatGptAccount {
  const until = limit?.limited?.until;
  const limitedUntil = !account.signedOut && until && until > Date.now() ? until : undefined;
  return {
    id: account.id,
    email: account.email,
    plan: account.plan,
    priority: account.priority ?? "normal",
    state: account.signedOut ? "signed_out" : limitedUntil ? "limited" : "ready",
    windows: limit?.windows ?? [],
    ...(limitedUntil ? { limitedUntil } : {}),
  };
}

/** One call with the account's token, renewed and repeated once if it is refused. */
export async function sendAs(
  account: StoredAccount,
  url: string,
  init: RequestInit,
  signal: AbortSignal,
  renew: () => Promise<StoredAccount | undefined>,
): Promise<Response> {
  const once = (current: StoredAccount) =>
    fetch(url, {
      ...init,
      headers: { ...init.headers, ...accountHeaders(current) },
      redirect: "error",
      signal,
    });
  const response = await once(account);
  if (response.status !== 401) return response;
  const renewed = await renew();
  return renewed ? once(renewed) : response;
}

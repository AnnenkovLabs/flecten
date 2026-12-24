export interface Retry {
  until: number;
  kind: string;
}

/** The retry of the main chat, for cards that are not handed their own. */
export const retryStatus = $state<Retry>({ until: 0, kind: "" });

export function setRetry(retry: Retry, until: number, kind: string): void {
  retry.until = until;
  retry.kind = kind;
}

export function clearRetry(retry: Retry): void {
  if (retry.until !== 0) retry.until = 0;
}

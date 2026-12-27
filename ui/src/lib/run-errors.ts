import { i18n, t } from "./i18n.svelte";
/** Error cards and retry status: user-facing reasons, reset times and the continue rule. */

export type LimitKind = "rate" | "five_hour" | "weekly" | "billing" | "model_quota";

export interface ErrorItem {
  kind: "error";
  /** The refused message is back in the composer, so sending from there is the retry. */
  returned?: boolean;
  id: string;
  text: string;
  code?: string;
  reason?: string;
  status?: number;
  providerCode?: string;
  at?: string;
  /** Provider limit that ended the run and, when known, its reset time (epoch ms). */
  limit?: LimitKind;
  resetAt?: number;
}

export type ErrorCardKind =
  | "billing"
  | "auth"
  | "permission"
  | "not_found"
  | "content_policy"
  | "invalid_request"
  | "context_length"
  | "rate_limit"
  | "generic";

export interface ErrorCardView {
  kind: ErrorCardKind;
  title: string;
  description: string;
  tone: "warn" | "error";
  action: "providers" | "compact" | "continue" | "retry";
  badge?: string;
}

const BILLING_CODES = new Set([
  "insufficient_quota",
  "insufficient_credits",
  "billing_hard_limit_reached",
  "billing_not_active",
  "payment_required",
]);

const CONTEXT_CODES = new Set([
  "context_length_exceeded",
  "context_window_exceeded",
  "token_limit_exceeded",
  "max_tokens_exceeded",
  "request_too_large",
  "string_above_max_length",
]);

const INVALID_REQUEST_CODES = new Set(["invalid_request", "invalid_request_error", "bad_request"]);

const ERROR_REASONS: Record<string, string> = {
  get invalid_input() {
    return t("Request rejected. Check your message and settings.");
  },
  get provider_failed() {
    return t("The provider did not respond. Check your API key, model, and network connection.");
  },
  get context_overflow() {
    return t("Context is full. Compress the history or start a new task.");
  },
  get cancelled() {
    return t("Run canceled.");
  },
  get startup_failed() {
    return t("The core could not start. Check your installation and settings.");
  },
  get project_locked() {
    return t(
      "This project is already open in another Flecten window. Close it and send the message again, or open a different project.",
    );
  },
  get protocol() {
    return t("The core returned an invalid response.");
  },
  get config() {
    return t("The provider is not configured. Open Settings and check the key.");
  },
  get agent_exit() {
    return t("Connection to the core was lost. Start the task again.");
  },
  get bridge() {
    return t("The core is only available in the app.");
  },
  get provider_limit() {
    return t("The provider reached its limit.");
  },
};

const LIMIT_REASONS: Record<LimitKind, string> = {
  get model_quota() {
    return t("The provider reached its limit.");
  },
  get rate() {
    return t("The provider rate-limited requests.");
  },
  get five_hour() {
    return t("The subscription's 5-hour limit has been reached.");
  },
  get weekly() {
    return t("The subscription's weekly limit has been reached.");
  },
  get billing() {
    return t("Your provider account has run out of funds. Add funds or use a different key.");
  },
};

/** Errors after which the task can resume from history via Continue. */
const RESUMABLE = new Set(["provider_failed", "provider_limit", "context_overflow", "agent_exit"]);

export function formatReset(at: number, now: number = Date.now()): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString(i18n.locale, { hour: "2-digit", minute: "2-digit" });
  if (new Date(now).toDateString() === date.toDateString()) return t("at {0}", [time]);
  const day = date.toLocaleDateString(i18n.locale, { day: "numeric", month: "long" });
  return t("{0} at {1}", [day, time]);
}

export function errorReason(item: ErrorItem, now: number = Date.now()): string {
  if (item.limit) {
    const base = LIMIT_REASONS[item.limit];
    return item.resetAt === undefined
      ? base
      : t("{0} Resets {1}.", [base, formatReset(item.resetAt, now)]);
  }
  // The provider answered with an error of its own, so the text in the details is the reason.
  const answered = item.reason === "provider_server" || item.reason === "stream_provider_error";
  return (
    (answered ? undefined : ERROR_REASONS[item.code ?? ""]) ??
    t("The run stopped with an error. See the reason below.")
  );
}

export function canContinue(item: ErrorItem): boolean {
  const providerCode = item.providerCode?.trim().toLowerCase() ?? "";
  if (
    item.limit === "billing" ||
    BILLING_CODES.has(providerCode) ||
    providerCode === "authentication_error" ||
    providerCode === "permission_error" ||
    providerCode === "not_found_error" ||
    providerCode === "content_policy_violation" ||
    INVALID_REQUEST_CODES.has(providerCode)
  ) {
    return false;
  }
  return RESUMABLE.has(item.code ?? "provider_failed");
}

/** Deterministic per-error presentation driven strictly by typed codes and HTTP status. */
export function classifyErrorCard(item: ErrorItem, now: number = Date.now()): ErrorCardView {
  const providerCode = item.providerCode?.trim().toLowerCase() ?? "";
  const badge = providerCode || (item.status !== undefined ? `HTTP ${item.status}` : undefined);

  if (item.limit === "billing" || BILLING_CODES.has(providerCode) || item.status === 402) {
    return {
      kind: "billing",
      title: t("Out of credits"),
      description: t(
        "Your provider account has run out of funds. Add funds or use a different key.",
      ),
      tone: "warn",
      action: "providers",
      ...(badge ? { badge } : {}),
    };
  }
  if (
    providerCode === "authentication_error" ||
    item.reason === "missing_api_key" ||
    item.status === 401 ||
    item.code === "config"
  ) {
    return {
      kind: "auth",
      title: t("Authentication failed"),
      description: t("Your API key was rejected or is missing. Check the key in Providers."),
      tone: "warn",
      action: "providers",
      ...(badge ? { badge } : {}),
    };
  }
  if (providerCode === "permission_error" || item.status === 403) {
    return {
      kind: "permission",
      title: t("Access denied"),
      description: t("This key does not have permission for the selected model or endpoint."),
      tone: "error",
      action: "providers",
      ...(badge ? { badge } : {}),
    };
  }
  if (providerCode === "not_found_error" || item.status === 404) {
    return {
      kind: "not_found",
      title: t("Model not found"),
      description: t(
        "The provider could not find this model or endpoint. Choose another model in Providers.",
      ),
      tone: "warn",
      action: "providers",
      ...(badge ? { badge } : {}),
    };
  }
  if (providerCode === "content_policy_violation") {
    return {
      kind: "content_policy",
      title: t("Blocked by safety policy"),
      description: t(
        "The provider's safety filter blocked this request. Rephrase your prompt and try again.",
      ),
      tone: "error",
      action: "retry",
      ...(badge ? { badge } : {}),
    };
  }
  if (CONTEXT_CODES.has(providerCode) || item.code === "context_overflow" || item.status === 413) {
    return {
      kind: "context_length",
      title: t("Context window is full"),
      description: t(
        "The conversation still exceeds the model limit after split compaction. Compact history or start a new task.",
      ),
      tone: "warn",
      action: "compact",
      ...(badge ? { badge } : {}),
    };
  }
  if (item.code === "run_rejected") {
    return {
      kind: "invalid_request",
      title: t("Could not send"),
      description: t("Request rejected. Check your message and settings."),
      tone: "error",
      action: "retry",
    };
  }
  if (
    INVALID_REQUEST_CODES.has(providerCode) ||
    item.status === 400 ||
    item.status === 422 ||
    item.code === "invalid_input"
  ) {
    return {
      kind: "invalid_request",
      title: t("Invalid request"),
      description: t(
        "The provider rejected the request parameters. Check your model settings or attachments.",
      ),
      tone: "error",
      action: "retry",
      ...(badge ? { badge } : {}),
    };
  }
  if (item.limit) {
    return {
      kind: "rate_limit",
      title: t("Usage limit reached"),
      description: errorReason(item, now),
      tone: "warn",
      action: "continue",
      ...(badge ? { badge } : {}),
    };
  }
  return {
    kind: "generic",
    title: t("Run stopped"),
    description: errorReason(item, now),
    tone: "error",
    action: canContinue(item) ? "continue" : "retry",
    ...(badge ? { badge } : {}),
  };
}

const RETRY_LABELS: Record<string, string> = {
  get model_quota() {
    return t("The provider reached its limit.");
  },
  get rate_limit() {
    return t("Rate limit");
  },
  get quota_5h() {
    return t("5-hour limit");
  },
  get quota_weekly() {
    return t("Weekly limit");
  },
  get network() {
    return t("No connection to provider");
  },
  get server() {
    return t("Provider error");
  },
  get context() {
    return t("Compacting context and retrying");
  },
};

export function retryLabel(kind: string): string {
  return RETRY_LABELS[kind] ?? t("Retrying request");
}

const FALLBACK_REASONS: Record<string, string> = {
  get rate_limit() {
    return t("the primary model hit its rate limit");
  },
  get quota() {
    return t("the primary model ran out of quota");
  },
  get server() {
    return t("the primary model's provider returned an error");
  },
  get network() {
    return t("no connection to the primary model");
  },
  get timeout() {
    return t("the primary model did not respond in time");
  },
  get proxy() {
    return t("the proxy blocked the request to the primary model");
  },
  get circuit_open() {
    return t("the primary model failed recently, so the request went straight to the next model");
  },
};

/** Why failover moved the request, in words: the `reason` of `model.fallback`. */
export function fallbackReason(reason: string): string {
  return FALLBACK_REASONS[reason] ?? t("the primary model did not respond");
}

/** Countdown under the live status while a request waits for its retry. */
export function retryMeta(until: number, now: number): string {
  const left = until - now;
  if (left < 1_000) return t("sending again");
  if (left < 60_000) return t("retrying in {0} s", [Math.ceil(left / 1_000)]);
  if (left < 3_600_000) {
    return t("resuming automatically in {0} min, {1}", [
      Math.ceil(left / 60_000),
      formatReset(until, now),
    ]);
  }
  return t("resuming automatically {0}", [formatReset(until, now)]);
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

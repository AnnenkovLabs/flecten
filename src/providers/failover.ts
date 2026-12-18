import type { FailoverConfig, ProviderConfig } from "../config/schema";
import { HarnessError } from "../errors";
import {
  CONTEXT_CODES,
  collectErrorCodes,
  hasRequestImages,
  isRecord,
  kindFromProviderCode,
  messageOf,
  NETWORK_CODES,
  numberValue,
  QUOTA_CODES,
  stripRequestImages,
  waitWithSignal,
} from "./failover-codes";
import { retryDelayMs } from "./http";
import type { LimitKind } from "./limit-windows";
import { outputIssue } from "./output-issue";
import { type ProviderResponse, ProviderResponseError } from "./response";
import { StreamError } from "./sse";
import { TransportError } from "./transport";
import type { ModelEvent, ModelProvider, ModelRequest, OnRateLimit } from "./types";

export type ProviderFailureKind =
  | "rate_limit"
  | "quota"
  | "auth"
  | "context"
  | "server"
  | "network"
  | "timeout"
  | "aborted"
  | "proxy"
  | "invalid"
  | "unknown";

export interface ProviderFailureInit {
  response?: ProviderResponse | undefined;
  status?: number | undefined;
  retryable?: boolean | undefined;
  retryAfterMs?: number | undefined;
  limitKind?: LimitKind | undefined;
  resetAt?: number | undefined;
  providerCode?: string | undefined;
  cause?: unknown;
}

export class ProviderFailure extends HarnessError {
  readonly response: ProviderResponse | undefined;
  readonly kind: ProviderFailureKind;
  readonly status: number | undefined;
  readonly retryable: boolean;
  readonly retryAfterMs: number | undefined;
  readonly limitKind: LimitKind | undefined;
  readonly resetAt: number | undefined;
  readonly providerCode: string | undefined;

  constructor(kind: ProviderFailureKind, message: string, init: ProviderFailureInit = {}) {
    super(
      kind === "context"
        ? "context_overflow"
        : kind === "aborted"
          ? "cancelled"
          : kind === "invalid" || kind === "proxy"
            ? "invalid_input"
            : "provider_failed",
      message,
      init.cause === undefined ? undefined : { cause: init.cause },
    );
    this.name = "ProviderFailure";
    this.kind = kind;
    this.response = init.response;
    this.status = init.status;
    this.retryable = init.retryable ?? defaultRetryable(kind);
    this.retryAfterMs = init.retryAfterMs;
    this.limitKind = init.limitKind;
    this.resetAt = init.resetAt;
    this.providerCode = init.providerCode;
  }

  static from(error: unknown): ProviderFailure {
    if (error instanceof ProviderFailure) return error;
    if (error instanceof ProviderResponseError) {
      const code = error.providerCode;
      const fallback: ProviderFailureKind = error.kind === "bad_request" ? "invalid" : error.kind;
      return new ProviderFailure(kindFromProviderCode(code, fallback), error.message, {
        retryable: error.retryable,
        response: error.response,
        ...(error.status === undefined ? {} : { status: error.status }),
        ...(error.retryAfterMs === undefined ? {} : { retryAfterMs: error.retryAfterMs }),
        ...(error.limitKind === undefined ? {} : { limitKind: error.limitKind }),
        ...(error.resetAt === undefined ? {} : { resetAt: error.resetAt }),
        ...(code === undefined ? {} : { providerCode: code }),
        cause: error,
      });
    }
    if (error instanceof TransportError) {
      const kind = transportKind(error);
      return new ProviderFailure(kind, error.message, {
        ...(error.status === undefined ? {} : { status: error.status }),
        retryable: defaultRetryable(kind) && error.retryable,
        ...(error.retryAfterMs === undefined ? {} : { retryAfterMs: error.retryAfterMs }),
        ...(error.limitKind === undefined ? {} : { limitKind: error.limitKind }),
        ...(error.resetAt === undefined ? {} : { resetAt: error.resetAt }),
        ...(error.providerCode === undefined ? {} : { providerCode: error.providerCode }),
        cause: error,
      });
    }
    if (error instanceof StreamError) {
      const code = error.providerCode;
      const fallback: ProviderFailureKind =
        error.limitKind === "billing"
          ? "quota"
          : error.kind === "rate_limit" ||
              error.kind === "server" ||
              error.kind === "network" ||
              error.kind === "timeout"
            ? error.kind
            : code
              ? "invalid"
              : "unknown";
      return new ProviderFailure(kindFromProviderCode(code, fallback), error.message, {
        retryable: error.retryable,
        ...(error.status === undefined ? {} : { status: error.status }),
        ...(error.retryAfterMs === undefined ? {} : { retryAfterMs: error.retryAfterMs }),
        ...(error.limitKind === undefined ? {} : { limitKind: error.limitKind }),
        ...(error.resetAt === undefined ? {} : { resetAt: error.resetAt }),
        ...(code === undefined ? {} : { providerCode: code }),
        cause: error,
      });
    }
    if (error instanceof HarnessError) {
      const kind: ProviderFailureKind =
        error.code === "context_overflow"
          ? "context"
          : error.code === "cancelled"
            ? "aborted"
            : error.code === "invalid_input"
              ? "invalid"
              : "unknown";
      return new ProviderFailure(kind, error.message, { cause: error });
    }
    if (isRecord(error) && error.name === "AbortError") {
      return new ProviderFailure("aborted", "provider request aborted", { cause: error });
    }
    if (isRecord(error)) {
      const status = numberValue(error.status) ?? numberValue(error.statusCode);
      const code = typeof error.code === "string" ? error.code.toUpperCase() : "";
      if (NETWORK_CODES.has(code)) {
        return new ProviderFailure("network", messageOf(error), { cause: error });
      }
      if (status !== undefined) {
        const kind = classifyStatusKind(status, "");
        const retryAfterMs = numberValue(error.retryAfterMs);
        return new ProviderFailure(kind, messageOf(error), {
          status,
          ...(retryAfterMs === undefined ? {} : { retryAfterMs }),
          cause: error,
        });
      }
    }
    return new ProviderFailure("unknown", error instanceof Error ? error.message : String(error), {
      cause: error,
    });
  }
}

function defaultRetryable(kind: ProviderFailureKind): boolean {
  return kind === "rate_limit" || kind === "server" || kind === "network" || kind === "timeout";
}

function transportKind(error: TransportError): ProviderFailureKind {
  if (error.reason === "aborted") return "aborted";
  if (error.reason === "proxy") return "proxy";
  if (error.reason === "timeout") return "timeout";
  if (error.reason === "network") return "network";
  if (error.limitKind === "rate") return "rate_limit";
  if (error.limitKind !== undefined) return "quota";
  return classifyStatusKind(error.status, error.bodyText);
}

export function structuredErrorCodes(bodyText: string): string[] {
  if (!bodyText) return [];
  try {
    const parsed = JSON.parse(bodyText) as unknown;
    const output: string[] = [];
    collectErrorCodes(parsed, output);
    return output;
  } catch {
    return [];
  }
}

export function classifyStatusKind(status: number | undefined, bodyText = ""): ProviderFailureKind {
  const codes = structuredErrorCodes(bodyText);
  if (codes.some((code) => QUOTA_CODES.has(code)) || status === 402) return "quota";
  if (codes.some((code) => CONTEXT_CODES.has(code)) || status === 413) return "context";
  if (status === 401 || status === 403) return "auth";
  if (status === 429) return "rate_limit";
  if (status === 408) return "timeout";
  if (status === 409 || status === 425) return "server";
  if (status !== undefined && status >= 500 && status <= 599) return "server";
  if (status === 400 || status === 404 || status === 422) return "invalid";
  return "unknown";
}

export interface FailoverTarget {
  provider: string;
  model: string;
}

export function targetKey(target: FailoverTarget): string {
  return `${target.provider}:${target.model}`;
}

export function buildFailoverPlan(
  primary: FailoverTarget,
  config?: FailoverConfig,
  providers: Record<string, Pick<ProviderConfig, "failoverModels">> = {},
): FailoverTarget[] {
  if (config?.enabled === false) return [primary];
  const plan: FailoverTarget[] = [];
  const seen = new Set<string>();
  const add = (target: FailoverTarget): void => {
    const key = targetKey(target);
    if (seen.has(key)) return;
    seen.add(key);
    plan.push(target);
  };
  add(primary);
  for (const model of providers[primary.provider]?.failoverModels ?? []) {
    add({ provider: primary.provider, model });
  }
  for (const target of config?.providers ?? []) add(target);
  return plan;
}

export interface CircuitBreakerOptions {
  failureThreshold?: number;
  cooldownMs?: number;
  now?: () => number;
}

export type CircuitState = "closed" | "open" | "half-open";

export class CircuitBreaker {
  readonly failureThreshold: number;
  readonly cooldownMs: number;

  private readonly now: () => number;
  private readonly failures = new Map<string, number>();
  private readonly openUntil = new Map<string, number>();

  constructor(options: CircuitBreakerOptions = {}) {
    this.failureThreshold = options.failureThreshold ?? 3;
    this.cooldownMs = options.cooldownMs ?? 30_000;
    this.now = options.now ?? Date.now;
  }

  state(target: FailoverTarget): CircuitState {
    const until = this.openUntil.get(targetKey(target));
    if (until === undefined) return "closed";
    return this.now() < until ? "open" : "half-open";
  }

  canAttempt(target: FailoverTarget): boolean {
    return this.state(target) !== "open";
  }

  recordSuccess(target: FailoverTarget): void {
    const key = targetKey(target);
    this.failures.delete(key);
    this.openUntil.delete(key);
  }

  recordFailure(target: FailoverTarget): CircuitState {
    const key = targetKey(target);
    const count = (this.failures.get(key) ?? 0) + 1;
    this.failures.set(key, count);
    if (count >= this.failureThreshold) {
      this.openUntil.set(key, this.now() + this.cooldownMs);
      return "open";
    }
    return this.state(target);
  }
}

export interface FailoverAttempt {
  target: FailoverTarget;
  failure?: ProviderFailure;
  skipped?: boolean;
}

export interface FailoverBudget {
  remaining: number;
}

export interface FailoverStreamOptions {
  plan: FailoverTarget[];
  run(target: FailoverTarget): AsyncIterable<ModelEvent>;
  signal?: AbortSignal;
  config?: FailoverConfig;
  breaker?: CircuitBreaker;
  budget?: FailoverBudget;
  onRateLimit?: OnRateLimit | undefined;
  sleep?: (ms: number, signal?: AbortSignal) => Promise<void>;
  random?: () => number;
  onAttempt?: (attempt: FailoverAttempt) => void;
  stopOn?: (failure: ProviderFailure) => boolean;
}

export async function* streamWithFailover(
  options: FailoverStreamOptions,
): AsyncGenerator<ModelEvent> {
  const config = options.config;
  const breaker =
    options.breaker ??
    new CircuitBreaker({
      ...(config?.failureThreshold === undefined
        ? {}
        : { failureThreshold: config.failureThreshold }),
      ...(config?.cooldownMs === undefined ? {} : { cooldownMs: config.cooldownMs }),
    });
  const sleep = options.sleep ?? waitWithSignal;
  const random = options.random ?? Math.random;
  const budget = options.budget ?? { remaining: config?.retryBudget ?? 2 };
  let lastFailure: ProviderFailure | undefined;

  for (const target of options.plan) {
    if (options.signal?.aborted) {
      throw new ProviderFailure("aborted", "provider failover aborted");
    }
    if (!breaker.canAttempt(target)) {
      options.onAttempt?.({ target, skipped: true });
      continue;
    }
    let attempt = 0;
    while (true) {
      let emitted = false;
      try {
        for await (const event of options.run(target)) {
          if (!["response", "usage", "route"].includes(event.type)) emitted = true;
          yield event;
        }
        breaker.recordSuccess(target);
        return;
      } catch (error) {
        if (options.signal?.aborted) {
          if (
            options.signal.reason instanceof TransportError &&
            options.signal.reason.reason === "timeout"
          ) {
            throw new ProviderFailure("timeout", options.signal.reason.message, {
              retryable: true,
              cause: error,
            });
          }
          throw new ProviderFailure("aborted", "provider failover aborted", { cause: error });
        }
        // The agent can correct generated output. Do not open a circuit or replay
        // an unchanged request on a different provider before it gets that chance.
        if (outputIssue(error)) throw error;
        const failure = ProviderFailure.from(error);
        lastFailure = failure;
        if (failure.kind === "aborted") throw failure;
        breaker.recordFailure(target);
        options.onAttempt?.({ target, failure });
        if (emitted || options.stopOn?.(failure)) throw failure;
        const retry = failure.retryable && budget.remaining > 0 && breaker.canAttempt(target);
        if (!retry) break;
        budget.remaining -= 1;
        const delay = retryDelayMs(attempt, failure.retryAfterMs, random);
        if (failure.kind === "rate_limit") options.onRateLimit?.(attempt + 1, delay);
        await sleep(delay, options.signal);
        attempt += 1;
      }
    }
  }

  throw (
    lastFailure ??
    new ProviderFailure("unknown", "provider failover exhausted every target without a result")
  );
}

const STOP_FAILURE_KINDS = new Set<ProviderFailureKind>(["auth", "context", "invalid"]);

export interface FailoverModelProvider extends ModelProvider {
  readonly lastUsed: FailoverTarget | undefined;
}

export interface FailoverModelProviderOptions {
  primary: FailoverTarget;
  plan(primary: FailoverTarget): FailoverTarget[];
  resolve(target: FailoverTarget): ModelProvider;
  supportsImages?: (target: FailoverTarget) => boolean;
  config?: FailoverConfig;
  onAttempt?: (attempt: FailoverAttempt) => void;
}

export function createFailoverProvider(
  options: FailoverModelProviderOptions,
): FailoverModelProvider {
  const config = options.config;
  const breaker = new CircuitBreaker({
    ...(config?.failureThreshold === undefined
      ? {}
      : { failureThreshold: config.failureThreshold }),
    ...(config?.cooldownMs === undefined ? {} : { cooldownMs: config.cooldownMs }),
  });
  const budget: FailoverBudget = { remaining: config?.retryBudget ?? 2 };
  let lastUsed: FailoverTarget | undefined;
  let selected: ModelProvider | undefined;

  return {
    id: options.primary.provider,
    model: options.primary.model,
    get protection() {
      return selected?.protection;
    },
    get lastUsed(): FailoverTarget | undefined {
      return lastUsed;
    },
    async *stream(
      request: ModelRequest,
      signal: AbortSignal,
      onRateLimit?: OnRateLimit,
    ): AsyncGenerator<ModelEvent> {
      const primary: FailoverTarget = { provider: options.primary.provider, model: request.model };
      // A cache probe cannot fail over or change the main stream's route, breaker or retry budget.
      if (request.purpose === "progress") {
        yield* options.resolve(primary).stream(request, signal);
        return;
      }
      /** Why the request left the targets before the current one: a failure kind or an open circuit. */
      let routeReason: string | undefined;
      const onAttempt = (attempt: FailoverAttempt): void => {
        if (attempt.failure) routeReason = attempt.failure.kind;
        else if (attempt.skipped) routeReason ??= "circuit_open";
        options.onAttempt?.(attempt);
      };
      const hasImages = hasRequestImages(request);
      const rawPlan = options.plan(primary);
      const effectivePlan = (() => {
        if (!hasImages || !options.supportsImages || rawPlan.length <= 1) return rawPlan;
        const [first, ...rest] = rawPlan;
        const visionFallbacks = rest.filter((target) => options.supportsImages?.(target) !== false);
        return first && visionFallbacks.length > 0 ? [first, ...visionFallbacks] : rawPlan;
      })();
      async function* run(target: FailoverTarget): AsyncGenerator<ModelEvent> {
        const isPrimary = target.provider === primary.provider && target.model === primary.model;
        let adapted =
          target.model === request.model ? request : { ...request, model: target.model };
        if (!isPrimary && hasImages && options.supportsImages?.(target) === false) {
          adapted = stripRequestImages(adapted, target.model);
        }
        let announced = isPrimary;
        const current = options.resolve(target);
        selected = current;
        for await (const event of current.stream(adapted, signal, onRateLimit)) {
          if (!announced && event.type !== "response") {
            // Announced with the first real output, so a fallback that fails silently stays retryable.
            announced = true;
            const reason = routeReason ?? "unknown";
            yield { type: "route", provider: target.provider, model: target.model, reason };
          }
          yield event;
        }
        lastUsed = target;
        if (isPrimary) {
          budget.remaining = config?.retryBudget ?? 2;
        }
      }
      yield* streamWithFailover({
        plan: effectivePlan,
        run,
        signal,
        ...(config === undefined ? {} : { config }),
        breaker,
        budget,
        stopOn: (failure) => STOP_FAILURE_KINDS.has(failure.kind),
        onAttempt,
        onRateLimit,
      });
    },
  };
}

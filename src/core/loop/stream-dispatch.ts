import { restoreToolArguments } from "../../security/provider-secrets/tool-arguments";
import type { ToolContext } from "../../tools/types";
import type { ToolCall, ToolResult } from "../types";
import { externalDirectories } from "./external-access";
import { permissionRequest } from "./permission-request";
import type { LoopOptions } from "./types";

const SPECULATIVE_READ_TOOLS = new Set(["read", "grep", "glob"]);

interface SpeculativeEntry {
  readonly controller: AbortController;
  readonly promise: Promise<ToolResult>;
  readonly permissionRevision?: string | undefined;
}

export type SpeculativeDispatchOptions = Pick<
  LoopOptions,
  "tools" | "signal" | "hooks" | "provider"
> & {
  parallelTools?: boolean | undefined;
  stopSignal?: AbortSignal | undefined;
  toolContext: Partial<LoopOptions["toolContext"]> &
    Pick<LoopOptions["toolContext"], "inspectImage">;
};

function hasFullToolContext(
  ctx: SpeculativeDispatchOptions["toolContext"],
): ctx is Omit<ToolContext, "signal"> {
  return (
    typeof ctx.cwd === "string" &&
    typeof ctx.logDir === "string" &&
    ctx.limits !== undefined &&
    ctx.reads !== undefined
  );
}

/**
 * Speculatively dispatches pure read-only tool calls during model streaming when
 * parallelTools is enabled, no preToolUse hooks exist, and permissions allow read without prompts.
 */
export class SpeculativeReadDispatcher {
  readonly #options: SpeculativeDispatchOptions;
  readonly #baseContext: Omit<ToolContext, "signal">;
  readonly #entries = new Map<string, SpeculativeEntry>();
  readonly #cancelledIds = new Set<string>();
  readonly #pendingChecks: Promise<void>[] = [];
  #cancelledAll = false;

  private constructor(
    options: SpeculativeDispatchOptions,
    baseContext: Omit<ToolContext, "signal">,
  ) {
    this.#options = options;
    this.#baseContext = baseContext;
  }

  static create(options: SpeculativeDispatchOptions): SpeculativeReadDispatcher | undefined {
    if (options.parallelTools !== true) return undefined;
    if (options.hooks !== undefined && (!options.hooks.has || options.hooks.has("preToolUse"))) {
      return undefined;
    }
    if (options.signal.aborted || options.stopSignal?.aborted) return undefined;
    if (!hasFullToolContext(options.toolContext)) return undefined;
    return new SpeculativeReadDispatcher(options, options.toolContext);
  }

  dispatch(call: ToolCall): void {
    if (
      this.#baseContext.childInbox?.paused ||
      this.#cancelledAll ||
      this.#cancelledIds.has(call.id)
    )
      return;
    const canonical = this.#options.tools.canonicalName(call.name);
    if (!SPECULATIVE_READ_TOOLS.has(canonical)) return;
    if (this.#options.tools.source(canonical) !== "builtin") return;
    const check = this.#tryDispatch(call, canonical).catch(() => undefined);
    this.#pendingChecks.push(check);
  }

  async #tryDispatch(call: ToolCall, canonical: string): Promise<void> {
    if (
      this.#cancelledAll ||
      this.#cancelledIds.has(call.id) ||
      this.#options.signal.aborted ||
      this.#options.stopSignal?.aborted
    )
      return;
    const base: ToolContext = {
      ...this.#baseContext,
      ...this.#baseContext.security?.(),
      signal: this.#options.signal,
      providerProtection:
        this.#options.provider?.protection ?? this.#baseContext.providerProtection,
    };
    let candidate = call;
    if (base.providerProtection) {
      try {
        candidate = {
          ...candidate,
          args: restoreToolArguments(base.providerProtection.vault, canonical, candidate.args),
        };
      } catch {
        return;
      }
    }
    const prepared = this.#options.tools.prepare(candidate);
    if (prepared.error) return;
    if (this.#baseContext.contextPages?.guard([prepared.call])) return;
    const tool = this.#options.tools.get(prepared.call.name);
    if (!tool) return;
    const request = await permissionRequest(prepared.call, tool, base);
    if (request) {
      const external = await externalDirectories(request, base);
      if (external.length > 0) return;
      if (base.sandbox) {
        for (const path of request.paths ?? []) {
          const check = await base.sandbox.checkRead(path);
          if (!check.allowed) return;
        }
      }
      if (base.permissions) {
        const decision = base.permissions.check(request);
        if (decision.policy !== "allow" && !(decision.policy === "auto" && !decision.review)) {
          return;
        }
      }
    }
    if (
      this.#cancelledAll ||
      this.#cancelledIds.has(call.id) ||
      this.#options.signal.aborted ||
      this.#options.stopSignal?.aborted
    )
      return;
    const controller = new AbortController();
    const signals = [this.#options.signal, controller.signal];
    if (this.#options.stopSignal) signals.push(this.#options.stopSignal);
    const combined = AbortSignal.any(signals);
    const promise = this.#options.tools.run(prepared.call, { ...base, signal: combined });
    promise.catch(() => undefined);
    this.#entries.set(call.id, {
      controller,
      promise,
      permissionRevision: base.permissions?.revision,
    });
  }

  async consume(
    callId: string,
    currentRevision: string | undefined,
    fallback: () => Promise<ToolResult>,
  ): Promise<ToolResult> {
    if (this.#pendingChecks.length > 0) {
      await Promise.allSettled(this.#pendingChecks.splice(0));
    }
    const entry = this.#entries.get(callId);
    if (!entry) return fallback();
    this.#entries.delete(callId);
    if (entry.permissionRevision !== currentRevision) {
      entry.controller.abort(new Error("Permission revision changed"));
      return fallback();
    }
    return entry.promise;
  }

  cancel(callId: string): void {
    this.#cancelledIds.add(callId);
    const entry = this.#entries.get(callId);
    if (!entry) return;
    this.#entries.delete(callId);
    entry.controller.abort(new Error("Speculative tool call cancelled"));
  }

  cancelAll(): void {
    this.#cancelledAll = true;
    for (const entry of this.#entries.values()) {
      entry.controller.abort(new Error("Speculative tool batch cancelled"));
    }
    this.#entries.clear();
  }
}

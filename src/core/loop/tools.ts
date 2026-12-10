import { permissionRequestKey } from "../../security/permission-request-key";
import { ProtectedOutputBuffer } from "../../security/provider-secrets/output-buffer";
import { restoreToolArguments } from "../../security/provider-secrets/tool-arguments";
import type { PermissionRequest } from "../../security/types";
import { ToolRegistry } from "../../tools/registry";
import type { ToolContext } from "../../tools/types";
import { isInside } from "../../tools/util/paths";
import { isObject } from "../../util/json";
import { markdownData } from "../../util/markdown";
import type { HookOutcome } from "../hooks/types";
import type { ToolCall, ToolResult } from "../types";
import type { CallScope } from "./calls";
import { externalDirectories, externalRequest, withExternalAccess } from "./external-access";
import { acquireToolLock, PathMutexPool } from "./path-locks";
import { permissionRequest } from "./permission-request";
import { type PermissionReview, withPermissionReview } from "./permission-review";
import type { ShadowVerifier } from "./shadow-verify";
import type { SpeculativeReadDispatcher } from "./stream-dispatch";
import { authorizeCall, denied, recheckPermission } from "./tool-authorization";
import type { LoopEvent, LoopOptions } from "./types";

export type ToolExecutionOptions = Pick<
  LoopOptions,
  "tools" | "toolContext" | "signal" | "stopSignal" | "hooks" | "calls" | "parallelTools" | "goal"
> &
  Partial<Pick<LoopOptions, "provider" | "userSource">> & {
    permissionReviewTimeoutMs?: number;
    speculative?: SpeculativeReadDispatcher | undefined;
    shadowVerifier?: ShadowVerifier | undefined;
    sharedPathLocks?: PathMutexPool | undefined;
  };

function cancelled(result: ToolResult): ToolResult {
  const data = {
    ...(isObject(result.data) ? result.data : {}),
    errorKind: "aborted",
    cancelled: true,
  };
  return {
    ...result,
    ok: false,
    error:
      "User canceled this tool call; the process was stopped. Do not retry it without a new reason.",
    data,
  };
}

function withHookContext(result: ToolResult, outcome: HookOutcome): ToolResult {
  if (outcome.context.length === 0) return result;
  const ctx = outcome.context
    .map((text) => markdownData("Hook context", [["Source", "configured hook"]], text))
    .join("\n\n");
  return { ...result, output: result.output ? `${result.output}\n\n${ctx}` : ctx };
}

function emitHooks(outcome: HookOutcome | undefined, emit: (event: LoopEvent) => void): void {
  for (const hook of outcome?.runs ?? []) emit({ type: "hook.finished", hook });
}

function failBatch(
  calls: readonly ToolCall[],
  makeResult: () => ToolResult,
  emit: (e: LoopEvent) => void,
  results: ToolResult[],
): void {
  for (const call of calls) {
    const result = makeResult();
    emit({ type: "tool.started", call });
    emit({ type: "tool.finished", call, result });
    results.push(result);
  }
}

interface PreparedCall {
  call: ToolCall;
  hookInput: { sessionId: string; cwd: string; toolName: string; toolArgs: unknown };
  pre?: HookOutcome;
  request?: PermissionRequest;
  context: ToolContext;
  denied?: ToolResult;
  revision?: string;
  feedback?: string;
  review?: PermissionReview;
  intent?: string;
}

export async function executeCalls(
  calls: ToolCall[],
  options: ToolExecutionOptions,
  emit: (event: LoopEvent) => void,
  results: ToolResult[],
): Promise<void> {
  const inputs = calls.map((call) => options.tools.prepare(call));
  const pageGuard = options.toolContext.contextPages?.guard(
    calls.map((call, index) => {
      const candidate = inputs[index]?.call ?? call;
      return { ...candidate, name: options.tools.canonicalName(candidate.name) };
    }),
  );
  const fail = (error: string): ToolResult => ({ ok: false, output: "", error });
  if (pageGuard) {
    options.speculative?.cancelAll();
    failBatch(calls, () => fail(pageGuard), emit, results);
    return;
  }
  const pathLocks = options.sharedPathLocks ?? new PathMutexPool();
  const stopped = (): ToolResult => ({
    ok: false,
    output: "",
    error: "Run stopped by the user before this call started.",
    data: { errorKind: "aborted", aborted: true },
  });
  const context: ToolContext = {
    ...options.toolContext,
    ...options.toolContext.security?.(),
    permissionIntent: options.toolContext.permissionIntent ?? (() => options.userSource),
    signal: options.signal,
    providerProtection: options.provider?.protection ?? options.toolContext.providerProtection,
  };
  if (context.providerProtection)
    context.secrets = [...(context.secrets ?? []), ...context.providerProtection.vault.values];
  const protection = context.providerProtection;
  const hooks = options.hooks;
  if (protection && hooks)
    options = {
      ...options,
      hooks: {
        async run(event, input, signal) {
          return protection.vault.protect(
            await hooks.run(event, protection.vault.protect(input), signal),
          );
        },
      },
    };
  calls = calls.map((call, index) => inputs[index]?.call ?? call);
  const display = calls.map((call) => ({ ...call, name: options.tools.canonicalName(call.name) }));

  const runHook = async (
    event: Parameters<NonNullable<ToolExecutionOptions["hooks"]>["run"]>[0],
    payload: Parameters<NonNullable<ToolExecutionOptions["hooks"]>["run"]>[1],
    signal: AbortSignal,
  ): Promise<HookOutcome | undefined> => {
    const outcome = await options.hooks?.run(event, payload, signal);
    emitHooks(outcome, emit);
    return outcome;
  };
  const batch = options.stopSignal?.aborted
    ? undefined
    : await runHook(
        "toolBatch",
        {
          sessionId: context.sessionId,
          cwd: context.cwd,
          toolBatch: {
            tools: display
              .filter((_, i) => !inputs[i]?.error)
              .map((c) => ({ name: c.name, args: c.args })),
            parallel: options.parallelTools && calls.length > 1,
          },
        },
        options.signal,
      );
  if (batch?.blocked || options.stopSignal?.aborted) {
    options.speculative?.cancelAll();
    const blocked = () =>
      options.stopSignal?.aborted
        ? stopped()
        : denied(batch?.reason ?? "Tool batch denied by hook");
    failBatch(display, blocked, emit, results);
    return;
  }

  const prepare = async (call: ToolCall, callContext: ToolContext): Promise<PreparedCall> => {
    const protection = callContext.providerProtection;
    if (protection) {
      try {
        const name = options.tools.canonicalName(call.name);
        const kind = options.tools.source(name) === "builtin" ? name : "external";
        call = { ...call, args: restoreToolArguments(protection.vault, kind, call.args) };
      } catch (error) {
        return {
          call,
          context: callContext,
          hookInput: {
            sessionId: context.sessionId,
            cwd: context.cwd,
            toolName: call.name,
            toolArgs: call.args,
          },
          denied: denied(
            error instanceof Error ? error.message : "Invalid provider secret reference",
          ),
        };
      }
    }
    const normalized = options.tools.prepare(call);
    if (normalized.call) call = normalized.call;
    const hookInput = {
      sessionId: context.sessionId,
      cwd: context.cwd,
      toolName: call.name,
      toolArgs: protection ? protection.vault.protect(call.args) : call.args,
    };
    if (options.stopSignal?.aborted || callContext.signal.aborted)
      return { call, hookInput, context: callContext, denied: stopped() };
    if (normalized.error)
      return { call, hookInput, context: callContext, denied: normalized.error };
    const pre = await runHook("preToolUse", hookInput, callContext.signal);
    if (pre?.blocked) {
      const blocked: ToolResult = {
        ok: false,
        output: "",
        error: `Blocked by hook: ${pre.reason ?? "preToolUse denied the call"}`,
        data: { kind: "hook", event: "preToolUse" },
      };
      return { call, hookInput, context: callContext, pre, denied: withHookContext(blocked, pre) };
    }
    if (pre?.updatedInput) {
      const renormalized = options.tools.prepare({ ...call, args: pre.updatedInput });
      if (renormalized.error)
        return { call, hookInput, context: callContext, pre, denied: renormalized.error };
      if (renormalized.call) call = renormalized.call;
    }
    const intent = callContext.permissionIntent?.();
    const permission = await authorizeCall(call, options, callContext, emit);
    const shared = {
      call,
      hookInput,
      context: callContext,
      ...(permission.request ? { request: permission.request } : {}),
      ...(permission.review ? { review: permission.review } : {}),
      ...(pre ? { pre } : {}),
    };
    if (permission.error) {
      return { ...shared, denied: pre ? withHookContext(permission.error, pre) : permission.error };
    }
    return {
      ...shared,
      ...(intent === undefined ? {} : { intent }),
      ...(callContext.permissions ? { revision: callContext.permissions.revision } : {}),
      ...(permission.feedback !== undefined ? { feedback: permission.feedback } : {}),
    };
  };

  const run = async (call: ToolCall, current: ToolContext): Promise<ToolResult> => {
    const output = current.providerProtection
      ? new ProtectedOutputBuffer((text) => current.providerProtection?.vault.protect(text) ?? text)
      : undefined;
    // All nested calls spawned by this tool share one path-mutex pool so concurrent edits
    // to the same file serialize safely without deadlocking against the outer tool lock.
    const nestedPathLocks = new PathMutexPool();
    const callContext: ToolContext = {
      ...current,
      resolveTool: (name: string) => {
        const canonical = options.tools.canonicalName(name);
        const found = options.tools.get(canonical);
        if (!found) return undefined;
        if (
          found.source === "mcp" &&
          options.tools.deferredMcp &&
          !options.tools.activeMcpTools().includes(found.name)
        ) {
          return undefined;
        }
        return found;
      },
      listTools: () => options.tools.specs().map((spec) => spec.name),
      invokeTool: async (
        tool: import("../../tools/types").Tool,
        args: unknown,
        nestedContext: ToolContext = current,
      ): Promise<ToolResult> => {
        const nested: ToolResult[] = [];
        const { contextPages: _pages, ...isolatedContext } = nestedContext;
        await executeCalls(
          [{ id: `${call.id}-${crypto.randomUUID()}`, name: tool.name, args }],
          {
            ...options,
            tools: new ToolRegistry([tool], {
              limits: context.limits,
              authorize: (inner, ctx) => options.tools.authorize(inner.name, ctx),
            }),
            toolContext: isolatedContext,
            signal: nestedContext.signal,
            parallelTools: false,
            sharedPathLocks: nestedPathLocks,
          },
          (event) => {
            if (event.type === "hook.finished") emit(event);
            if (event.type === "tool.output") emit({ ...event, callId: call.id });
          },
          nested,
        );
        return nested[0] ?? { ok: false, output: "", error: "Nested tool did not run" };
      },
      reportOutput: (text: string) => {
        if (output) output.push(text);
        else emit({ type: "tool.output", callId: call.id, text });
      },
    };
    try {
      return await options.tools.run(call, callContext);
    } finally {
      const text = output?.finish();
      if (text) emit({ type: "tool.output", callId: call.id, text });
    }
  };

  const execute = async (prepared: PreparedCall): Promise<ToolResult> => {
    if (options.stopSignal?.aborted || prepared.context.signal.aborted) return stopped();
    if (prepared.denied) return prepared.denied;
    const canonical = options.tools.canonicalName(prepared.call.name);
    if (canonical === "done") {
      const doneOk = calls.every((c) =>
        ["done", "criterion", "context"].includes(options.tools.canonicalName(c.name)),
      );
      if (!doneOk)
        return fail("Call done alone, after all other tool results have been inspected.");
      const remaining = options.goal?.remainingCriteria() ?? [];
      if (remaining.length > 0)
        return fail(
          `Cannot finish while work remains:\n${remaining.map((c) => `- ${c}`).join("\n")}`,
        );
    }
    const isSubagent = canonical === "task";
    const args = isObject(prepared.call.args) ? prepared.call.args : {};
    const agent = typeof args.agent === "string" ? args.agent : "unknown";
    if (isSubagent) {
      const before = await runHook(
        "subagent",
        {
          ...prepared.hookInput,
          subagent: {
            agent,
            phase: "start",
            ...(typeof args.prompt === "string" ? { task: args.prompt } : {}),
          },
        },
        prepared.context.signal,
      );
      if (before?.blocked) return denied(before.reason ?? "Subagent denied by hook");
    }
    const task = async (): Promise<ToolResult> => {
      if (options.stopSignal?.aborted || prepared.context.signal.aborted) return stopped();
      const latest = withExternalAccess({ ...prepared.context, ...prepared.context.security?.() });
      const tool = options.tools.get(prepared.call.name);
      // Resolve paths again after waiting: a symlink may have changed while approval was open.
      const request = tool
        ? await permissionRequest(prepared.call, tool, latest)
        : prepared.request;
      if (request) {
        for (const root of await externalDirectories(request, latest)) {
          const decision = latest.permissions?.check(externalRequest(request, root));
          if (
            decision?.policy === "deny" ||
            (decision?.policy === "ask" && prepared.revision !== latest.permissions?.revision)
          )
            return denied(decision.reason);
          if (!isInside(latest.cwd, root, latest.authorizedExternalPaths))
            return denied("Directory access changed before execution. Request access again.");
        }
      }
      const blocked = await recheckPermission(request, latest);
      if (
        request &&
        prepared.request &&
        permissionRequestKey(request) !== permissionRequestKey(prepared.request)
      )
        return denied(
          "The operation's resources or risks changed while it was waiting. Request permission again for the current operation.",
        );
      if (
        request &&
        prepared.revision !== latest.permissions?.revision &&
        latest.permissions?.check(request).policy === "ask"
      )
        return denied(
          "Permission settings changed before execution. Request permission again under the current rules.",
        );
      if (
        prepared.review?.verdict === "allow" &&
        (prepared.intent === undefined || latest.permissionIntent?.() !== prepared.intent)
      )
        return denied("Human authorization changed before execution. Request permission again.");
      if (blocked) return blocked;
      if (
        canonical === "bash" &&
        options.shadowVerifier &&
        typeof args.command === "string" &&
        args.background !== true &&
        args.cwd === undefined &&
        args.expectedOutputs === undefined
      ) {
        const hit = await options.shadowVerifier.tryConsume(args.command);
        if (hit) return hit;
      }
      return options.speculative
        ? options.speculative.consume(prepared.call.id, latest.permissions?.revision, () =>
            run(prepared.call, latest),
          )
        : run(prepared.call, latest);
    };
    const needsLock = options.tools.isMutating(canonical);
    let taskRan = false;
    const runTask = async (): Promise<ToolResult> => {
      if (options.stopSignal?.aborted) return stopped();
      taskRan = true;
      return task();
    };
    let result = needsLock
      ? await acquireToolLock(
          pathLocks,
          canonical,
          prepared.call.args,
          context.cwd,
          runTask,
          prepared.context.signal,
        ).catch((err: unknown) => {
          if (options.stopSignal?.aborted || prepared.context.signal.aborted) return stopped();
          throw err;
        })
      : await runTask();
    if (isSubagent && taskRan) {
      await runHook(
        "subagent",
        {
          ...prepared.hookInput,
          subagent: { agent, phase: "stop", output: result.output, ok: result.ok },
        },
        prepared.context.signal,
      );
    }
    const postPayload = {
      ...prepared.hookInput,
      toolOk: result.ok,
      toolOutput: result.output,
      ...(result.error ? { toolError: result.error } : {}),
    };
    const post = taskRan
      ? await runHook("postToolUse", postPayload, prepared.context.signal)
      : undefined;
    if (post?.updatedOutput !== undefined) result = { ...result, output: post.updatedOutput };
    if (taskRan && !result.ok) {
      const failHook = await runHook("postToolUseFailure", postPayload, prepared.context.signal);
      if (failHook) result = withHookContext(result, failHook);
    }
    if (prepared.pre) result = withHookContext(result, prepared.pre);
    if (post) result = withHookContext(result, post);
    if (prepared.feedback !== undefined)
      result = {
        ...result,
        notice: [result.notice, `User feedback:\n${prepared.feedback}`]
          .filter(Boolean)
          .join("\n\n"),
      };
    return result;
  };

  const perform = async (call: ToolCall, shown: ToolCall): Promise<ToolResult> => {
    const scope: CallScope | undefined = options.calls?.open(call.id, options.signal);
    const current = {
      ...context,
      ...context.security?.(),
      signal: scope?.signal ?? options.signal,
    };
    emit({ type: "tool.started", call: shown });
    try {
      const prepared = await prepare(call, current);
      const result = await execute(prepared);
      const reviewed = withPermissionReview(
        scope?.cancelled() ? cancelled(result) : result,
        prepared.review,
      );
      const final = current.providerProtection
        ? current.providerProtection.vault.protect(reviewed)
        : reviewed;
      emit({ type: "tool.finished", call: shown, result: final });
      return final;
    } finally {
      options.speculative?.cancel(call.id);
      scope?.close();
    }
  };

  const isBatchable = (call: ToolCall): boolean => {
    const c = options.tools.canonicalName(call.name);
    return (
      !["skill", "module"].includes(options.tools.source(c)) &&
      !["context", "criterion", "done"].includes(c)
    );
  };
  try {
    if (options.parallelTools && calls.length > 1 && calls.every(isBatchable)) {
      results.push(...(await Promise.all(calls.map((c, i) => perform(c, display[i] ?? c)))));
      return;
    }
    const first = calls[0];
    const tail = calls.slice(1);
    if (
      options.parallelTools &&
      calls.length > 2 &&
      first &&
      options.tools.canonicalName(first.name) === "context" &&
      isObject(first.args) &&
      first.args.op === "begin" &&
      tail.every(isBatchable)
    ) {
      const firstResult = await perform(first, display[0] ?? first);
      results.push(firstResult);
      if (!firstResult.ok) {
        options.speculative?.cancelAll();
        const err = "Start one small logical page with context begin before using work tools.";
        failBatch(
          tail.map((c, i) => display[i + 1] ?? c),
          () => fail(err),
          emit,
          results,
        );
        return;
      }
      results.push(...(await Promise.all(tail.map((c, i) => perform(c, display[i + 1] ?? c)))));
    } else {
      for (let i = 0; i < calls.length; i += 1) {
        const call = calls[i];
        const shown = display[i];
        if (call && shown) results.push(await perform(call, shown));
      }
    }
  } finally {
    options.speculative?.cancelAll();
  }
}

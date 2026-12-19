import { createHash } from "node:crypto";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import delegatePrompt from "../../prompts/twin-delegate.md" with { type: "text" };
import repairPrompt from "../../prompts/twin-repair.md" with { type: "text" };
import { type TwinDecision, TwinDecisionSchema, type TwinSnapshot } from "../../shared/twin";
import { HarnessConfigSchema } from "../config/schema";
import { AttachmentReferencesSchema } from "../core/attachment-reference";
import { createSession, type SessionHandle, type SessionOptions } from "../core/session/session";
import type { ImagePart, RunResult, Usage } from "../core/types";
import { PermissionEngine } from "../security/permissions";
import { ToolRegistry } from "../tools/registry";
import type { InferenceTarget } from "../twin/inference";
import { TwinInferenceError } from "../twin/inference-error";
import { twinResponse } from "../twin/response";
import { twinTools } from "../twin/tools";
import type { TwinWorkspace } from "../twin/workspace";
import { Mutex } from "../util/mutex";

/** How long one look may take before Twin gives up on it. The watched agent never waits for this. */
const LOOK_TIMEOUT_MS = 10 * 60_000;

interface Running {
  handle: SessionHandle;
  model: string;
  workspace: TwinWorkspace;
  /** Looks at one chat never overlap: the next one waits until the last has really stopped. */
  turns: Mutex;
}

type TwinUsage = TwinSnapshot["training"]["usage"];

/** One agent per watched chat. It keeps its context between looks and dies with the chat. */
export class TwinAgents {
  readonly #running = new Map<string, Running>();

  /** Wakes the agent of this chat and returns what the user would say, if anything. */
  async look(
    chat: string,
    target: InferenceTarget,
    workspace: TwinWorkspace,
    message: string,
    signal: AbortSignal,
  ): Promise<TwinDecision> {
    const { handle, turns } = await this.#agent(chat, target, workspace);
    return turns.run(async () => {
      const deadline = AbortSignal.any([signal, AbortSignal.timeout(LOOK_TIMEOUT_MS)]);
      const spent = new SpentUsage(target);
      const unsubscribe = handle.subscribe((event) => {
        if (event.type === "usage") spent.add(event.usage, event.provider, event.model);
        if (event.type === "usage.unavailable") spent.missing += 1;
      });
      const stop = (): void => void handle.send({ type: "stop", mode: "force" });
      deadline.addEventListener("abort", stop, { once: true });
      try {
        let answer = await this.#run(handle, message, deadline);
        for (let repaired = false; ; repaired = true) {
          try {
            return TwinDecisionSchema.parse({
              ...(twinResponse(answer) as Record<string, unknown>),
              usage: spent.view(),
              provider: target.providerId,
              model: target.model,
            });
          } catch (error) {
            if (repaired) throw error;
            answer = await this.#run(handle, repairPrompt.trim(), deadline);
          }
        }
      } catch (error) {
        // A context that broke once would break every later look the same way.
        if (!signal.aborted) await this.close(chat);
        throw new TwinInferenceError(error, spent.view(), target.providerId, target.model);
      } finally {
        deadline.removeEventListener("abort", stop);
        unsubscribe();
      }
    }, signal);
  }

  async close(chat: string): Promise<void> {
    const running = this.#running.get(chat);
    if (!running) return;
    this.#running.delete(chat);
    await running.handle.dispose().catch(() => undefined);
    await rm(join(running.workspace.desk, "tmp"), { recursive: true, force: true });
  }

  async dispose(): Promise<void> {
    await Promise.all([...this.#running.keys()].map((chat) => this.close(chat)));
  }

  async #agent(chat: string, target: InferenceTarget, workspace: TwinWorkspace): Promise<Running> {
    const key = [target.providerId, target.model, target.variant, target.reasoning].join("\0");
    const current = this.#running.get(chat);
    if (current?.model === key) return current;
    await this.close(chat);
    const defaults = HarnessConfigSchema.parse({ useDefaults: false });
    const handle = createSession({
      limits: defaults.tools,
      loop: defaults.loop,
      context: defaults.context,
      ...target.session,
      ...mediaStore(),
      provider: target.provider,
      providerId: target.providerId,
      model: target.model,
      maxOutputTokens: target.maxOutputTokens ?? 16_384,
      ...(target.reasoning ? { reasoning: target.reasoning } : {}),
      ...(target.variant ? { variant: target.variant } : {}),
      modalities: target.modalities,
      price: target.price,
      ...(target.priceFor ? { priceFor: target.priceFor } : {}),
      cwd: workspace.cwd,
      system: delegatePrompt,
      tools: new ToolRegistry(twinTools(workspace), {
        limits: target.session?.limits ?? defaults.tools,
      }),
      responseFormat: "structured",
      permissions: confinedPermissions(),
      approvalTimeoutMs: 0,
      permissionActor: "twin",
      logDir: () => join(workspace.desk, "logs"),
    });
    const running = { handle, model: key, workspace, turns: new Mutex() };
    this.#running.set(chat, running);
    return running;
  }

  async #run(handle: SessionHandle, prompt: string, signal: AbortSignal): Promise<string> {
    let text = "";
    const unsubscribe = handle.subscribe((event) => {
      if (event.type === "message.finished" && event.text.trim()) text = event.text;
    });
    try {
      const result = (await handle.send({ type: "run", prompt })) as RunResult;
      signal.throwIfAborted();
      if (result.stopReason !== "end" && result.stopReason !== "done")
        throw new Error(result.summary || `Twin stopped early: ${result.stopReason}`);
      return text || result.summary;
    } finally {
      unsubscribe();
    }
  }
}

/**
 * Nobody is there to answer a prompt, so nothing asks. What Twin can touch is decided by its
 * tools and the OS sandbox around them, not by approvals.
 */
function confinedPermissions(): PermissionEngine {
  return new PermissionEngine({
    destructive: "allow",
    rules: (["read", "shell", "network", "external_path"] as const).map((action) => ({
      action,
      policy: "allow",
    })),
  });
}

/** Screenshots Twin opens stay with its session and never appear among the user's chats. */
function mediaStore(): Pick<SessionOptions, "saveMedia" | "loadMedia"> {
  const stored = new Map<string, ImagePart>();
  return {
    async saveMedia(_session, parts) {
      const refs = parts.map((part) => {
        const bytes = Buffer.from(part.data, "base64");
        const id = createHash("sha256").update(bytes).digest("hex");
        stored.set(id, part);
        return {
          id,
          mediaType: part.mediaType,
          bytes: bytes.length,
          ...(part.name ? { name: part.name } : {}),
          ...(part.estimatedTokens ? { estimatedTokens: part.estimatedTokens } : {}),
        };
      });
      return AttachmentReferencesSchema.parse(refs);
    },
    async loadMedia(_session, refs) {
      return refs.flatMap((ref) => stored.get(ref.id) ?? []);
    },
  };
}

class SpentUsage {
  missing = 0;
  readonly #charges: NonNullable<TwinUsage["charges"]> = [];

  constructor(private readonly target: InferenceTarget) {}

  add(usage: Usage, provider = this.target.providerId, model = this.target.model): void {
    const { input, output, cached } = usage;
    const { target } = this;
    const price =
      target.priceFor?.(provider, model) ??
      (provider === target.providerId && model === target.model ? target.price : undefined);
    const costUsd = price?.(usage);
    this.#charges.push({ input, output, cached, ...(costUsd === undefined ? {} : { costUsd }) });
  }

  view(): TwinUsage {
    const total = (key: "input" | "output" | "cached" | "costUsd") =>
      this.#charges.reduce((sum, charge) => sum + (charge[key] ?? 0), 0);
    const priced =
      !this.missing &&
      this.#charges.length > 0 &&
      this.#charges.every((charge) => charge.costUsd !== undefined);
    return {
      input: total("input"),
      output: total("output"),
      cached: total("cached"),
      ...(priced ? { costUsd: total("costUsd") } : {}),
      ...(this.#charges.length || this.missing
        ? { charges: this.#charges, missingRequests: this.missing }
        : { requested: false as const }),
    };
  }
}

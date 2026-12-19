import type { ModelChoice } from "../../shared/model-choice";
import type { TwinEpisode, TwinSnapshot } from "../../shared/twin";
import { type HarnessConfig, SandboxConfigSchema } from "../config/schema";
import { memoryDigest, safeMemoryText } from "../core/memory/sources";
import { createProvider } from "../providers/registry";
import type { ModelProvider } from "../providers/types";
import type { InferenceTarget } from "../twin/inference";
import type { TwinAdditions, TwinState } from "../twin/state";
import { mergeTwinAdditions } from "../twin/state";
import { configSecrets } from "./provider-secrets";
import { maxOutputTokens, modelContext } from "./provider-state";
import { inputModalities, osSandboxFor } from "./service-policy";
import { terminalSettings, usagePrice } from "./session-config";
import { sessionModelOptions } from "./session-model-options";
import { validateModelChoice, withModelChoice } from "./session-models";
import { projectTwin } from "./twin";
import { visionOptions } from "./vision";

export function appendTwinEntry(
  entries: TwinState["entries"],
  candidate: TwinState["candidates"][number],
  maxEntries: number,
): TwinState["entries"] {
  if (entries.some((entry) => entry.id === candidate.id)) return entries;
  if (entries.length >= maxEntries)
    throw new Error("Twin profile is full. Forget an obsolete trait before adding another.");
  return [...entries, { ...candidate, revision: 1, updatedAt: new Date().toISOString() }];
}

export function mergeTwinBatchState(
  state: TwinState,
  learned: TwinAdditions,
  usage: TwinSnapshot["training"]["usage"],
  maxEntries: number,
  markReady: boolean,
): TwinState {
  const merged = mergeTwinAdditions(state, learned, maxEntries, markReady);
  return {
    ...state,
    enabled: state.enabled || merged.accepted.length > 0,
    entries: merged.entries,
    candidates: merged.candidates,
    processed: merged.processed,
    training: {
      ...state.training,
      usage,
      ...(markReady
        ? {
            state: "ready" as const,
            message:
              "Twin learned these reactions and can now represent your taste to the Worker. You can edit any trait.",
          }
        : {}),
    },
  };
}

export function saveTwinFailure(
  error: unknown,
  usage: TwinSnapshot["training"]["usage"],
  aborted: boolean,
  secrets: readonly string[],
  state: TwinState,
  errorClass: abstract new (...args: never[]) => { usage: TwinSnapshot["training"]["usage"] },
): TwinState {
  const message = safeMemoryText(
    error instanceof Error ? error.message : String(error),
    secrets,
  ).slice(0, 2000);
  return {
    ...state,
    training: {
      ...state.training,
      usage: error instanceof errorClass ? error.usage : usage,
      state: aborted ? "cancelled" : "error",
      message,
    },
  };
}

export function persistTwinFailure(
  error: unknown,
  usage: TwinSnapshot["training"]["usage"],
  aborted: boolean,
  secrets: readonly string[],
  state: TwinState,
  errorClass: abstract new (...args: never[]) => { usage: TwinSnapshot["training"]["usage"] },
  save: (next: TwinState) => Promise<void>,
  fallback: (next: TwinState) => void,
): Promise<void> {
  const failed = saveTwinFailure(error, usage, aborted, secrets, state, errorClass);
  return save(failed).catch((saveError) => {
    const detail = saveError instanceof Error ? saveError.message : String(saveError);
    fallback({
      ...state,
      training: {
        ...failed.training,
        message: safeMemoryText(
          `${failed.training.message}\nTraining status could not be saved: ${detail}`,
          secrets,
        ).slice(0, 2000),
      },
    });
  });
}

/**
 * Turns a finished stretch of work into one learning item. Words without any work before them
 * need some length to mean anything; after work, even "no" does.
 */
export function buildObserveMessage(
  episode: TwinEpisode,
  secrets: readonly string[],
  processed: readonly string[],
) {
  const text = episode.text.trim();
  const clean = (value: string | undefined, limit: number) =>
    value?.trim() ? safeMemoryText(value.slice(-limit), secrets) : undefined;
  const before = clean(episode.before, 4000);
  const after = clean(episode.after, 4000);
  const preceding = clean(episode.precedingAssistant, 4000);
  const digest = memoryDigest(before ? `${text}\n${before}` : text);
  if (
    !text ||
    (!before && !preceding && text.length < 12) ||
    safeMemoryText(text, secrets) !== text ||
    processed.includes(digest)
  )
    return undefined;
  return {
    digest,
    message: {
      id: `source-flecten-${digest.slice(0, 24)}`,
      sourceId: "flecten" as const,
      sessionId: memoryDigest(episode.sessionId).slice(0, 32),
      reference: episode.reference ?? `session:${episode.sessionId}`,
      text,
      digest,
      ...(preceding ? { precedingAssistant: preceding } : {}),
      ...(before ? { before } : {}),
      ...(after ? { after } : {}),
    },
  };
}

export function createTwin(
  cwd: string,
  access: { config(): HarnessConfig; provider(): ModelProvider },
) {
  const target = (choice?: ModelChoice): InferenceTarget => {
    const base = access.config();
    const effective = choice ? withModelChoice(base, choice) : base;
    const provider = choice ? createProvider(effective).provider : access.provider();
    return {
      provider,
      model: effective.model,
      providerId: effective.provider,
      ...(effective.reasoning ? { reasoning: effective.reasoning } : {}),
      ...(effective.variant ? { variant: effective.variant } : {}),
      maxOutputTokens: maxOutputTokens(effective),
      modalities: inputModalities(effective),
      price: usagePrice(effective),
      priceFor: sessionModelOptions(effective, provider).priceFor,
      session: {
        limits: effective.tools,
        loop: effective.loop,
        context: modelContext(effective),
        vision: visionOptions(effective),
        terminal: terminalSettings(effective),
        secrets: () => configSecrets(access.config()),
      },
    };
  };
  return projectTwin({
    cwd,
    secrets: () => configSecrets(access.config()),
    validateChoice: (choice) => validateModelChoice(access.config(), choice),
    target: (choice) => target(choice ?? access.config().twin?.model),
    fallback: () => (access.config().twin?.model ? target() : undefined),
    access: () => {
      const config = access.config();
      const sandbox = config.sandbox ?? SandboxConfigSchema.parse({});
      const limits = osSandboxFor({ ...config, sandbox: { ...sandbox, enabled: true } }, cwd);
      return {
        network: sandbox.allowNetwork && config.permissions?.network !== "deny",
        deniedPaths: limits?.readDeniedPaths ?? [],
        envAllowlist: sandbox.envAllowlist,
      };
    },
  });
}

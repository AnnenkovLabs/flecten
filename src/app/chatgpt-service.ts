import { dirname } from "node:path";
import { CHATGPT_PROVIDER_ID, type ChatGptPriority, type ChatGptState } from "../../shared/chatgpt";
import { productEnv } from "../../shared/environment.cjs";
import { profilePath } from "../config/profile";
import { type HarnessConfig, type ModelConfig, ProviderConfigSchema } from "../config/schema";
import { VoiceConfigSchema } from "../config/voice";
import { actualizeModels } from "../providers/actualize";
import { fetchChatGptModels } from "../providers/chatgpt/models";
import { CHATGPT_ENDPOINTS, chatGptPool } from "../providers/chatgpt/pool";
import type { StoredAccount } from "../providers/chatgpt/store";
import { pickFallbackModel, reconcileProviderModels } from "./provider-model-reconcile";

/** The accounts live beside the saved config, in the directory `saveConfig` uses. */
export function openChatGpt(cwd: string): Promise<void> {
  const profile = profilePath(productEnv("CONFIG"));
  return chatGptPool.open(profile ? dirname(profile) : cwd);
}

/** Removing the provider signs its accounts out. */
export async function forgetRemovedChatGpt(before: HarnessConfig, after: HarnessConfig) {
  if (before.providers[CHATGPT_PROVIDER_ID] && !after.providers[CHATGPT_PROVIDER_ID]) {
    await chatGptPool.clear();
  }
}

/** The config after a sign-in: the provider, and what the person can use at once with it. */
function withChatGpt(
  config: HarnessConfig,
  models: Record<string, ModelConfig>,
  broken: boolean,
): HarnessConfig {
  const next = structuredClone(config);
  const existing = next.providers[CHATGPT_PROVIDER_ID];
  if (existing) {
    existing.models = actualizeModels(existing.models, models).models;
    existing.modelMetadataBaseline = structuredClone(models);
    reconcileProviderModels(next, CHATGPT_PROVIDER_ID);
  } else {
    next.providers[CHATGPT_PROVIDER_ID] = ProviderConfigSchema.parse({
      name: "ChatGPT",
      protocol: "openai-responses",
      baseUrl: `${CHATGPT_ENDPOINTS.api}/codex`,
      signIn: "chatgpt",
      models,
      modelMetadataBaseline: structuredClone(models),
      modelAutoRefresh: { enabled: true },
    });
  }
  const first = pickFallbackModel(next.providers[CHATGPT_PROVIDER_ID]?.models ?? {});
  if (broken && first) {
    next.provider = CHATGPT_PROVIDER_ID;
    next.model = first;
    delete next.variant;
  }
  if ((next.voice?.engine ?? "api") === "api" && !next.voice?.provider) {
    next.voice = VoiceConfigSchema.parse({ ...next.voice, provider: CHATGPT_PROVIDER_ID });
  }
  return next;
}

export function chatGptService(app: {
  config(): HarnessConfig;
  commit(next: () => HarnessConfig): Promise<void>;
  /** Why the current provider cannot run, if it cannot. */
  broken(): string | undefined;
  onRefresh?: (() => void) | undefined;
}) {
  async function complete(account: StoredAccount, signal: AbortSignal): Promise<void> {
    await chatGptPool.add(account);
    const models = await fetchChatGptModels(signal, account.id);
    signal.throwIfAborted();
    await app.commit(() => withChatGpt(app.config(), models, app.broken() !== undefined));
    app.onRefresh?.();
  }

  return {
    async state(refresh = false): Promise<ChatGptState> {
      if (refresh) await chatGptPool.refreshUsage();
      return chatGptPool.state();
    },
    login(): ChatGptState {
      chatGptPool.login(complete);
      return chatGptPool.state();
    },
    cancelLogin(): ChatGptState {
      chatGptPool.cancelLogin();
      return chatGptPool.state();
    },
    async remove(id: string): Promise<ChatGptState> {
      await chatGptPool.remove(id);
      app.onRefresh?.();
      return chatGptPool.state();
    },
    async prioritize(id: string, priority: ChatGptPriority): Promise<ChatGptState> {
      await chatGptPool.prioritize(id, priority);
      return chatGptPool.state();
    },
    subscribe: (listener: (state: ChatGptState) => void) => chatGptPool.subscribe(listener),
  };
}

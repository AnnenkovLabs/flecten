import { randomUUID } from "node:crypto";
import type { HarnessConfig, ProviderConfig } from "../config/schema";
import { actualizeModels } from "../providers/actualize";
import {
  catalogProviders,
  catalogStatus,
  formatModelName,
  syncCatalog,
} from "../providers/catalog";
import { fetchChatGptModels } from "../providers/chatgpt/models";
import { type DiscoverResult, discoverProvider, testProvider } from "../providers/discovery";
import { inspectProviderGateway } from "../providers/gateway-detection";
import { modelMetadata } from "../providers/model-metadata";
import { type ProbeResult, probeModel } from "../providers/probe";
import { resolveApiKey } from "../providers/registry";
import { imageModels } from "./image-ops";
import { pickFallbackModel, reconcileProviderModels } from "./provider-model-reconcile";
import { draftProviderConfig, redactProviderError } from "./provider-secrets";
import type { AppInfo, AppService, CatalogSummary } from "./service-types";
import { runWebSearchTest } from "./web-search-ops";

const DRAFT_TTL_MS = 5 * 60_000;

export interface ProviderOpsContext {
  cwd: string;
  config(): HarnessConfig;
  /** Saves the config, reloads it from disk and applies it to the running app. */
  commit(next: HarnessConfig): Promise<void>;
  info(): AppInfo;
}

type ProviderOps = Pick<
  AppService,
  | "test"
  | "modelMetadata"
  | "registerDraft"
  | "catalogList"
  | "catalogProvider"
  | "probeModel"
  | "actualizeProvider"
  | "inspectProvider"
  | "discover"
  | "catalogStatus"
  | "catalogSync"
  | "testWebSearch"
  | "imageModels"
> & { clearDrafts(): void };

function verifiedEntry(probe: ProbeResult) {
  return {
    text: probe.text,
    tools: probe.tools,
    ...(probe.reasoning ? { reasoning: true } : {}),
    at: new Date().toISOString(),
  };
}

/** Provider checks, drafts, probes and model refresh: everything that talks to a provider. */
export function providerOps(context: ProviderOpsContext): ProviderOps {
  const drafts = new Map<string, { provider: ProviderConfig; expiresAt: number }>();

  function pruneDrafts(): void {
    const now = Date.now();
    for (const [token, draft] of drafts) {
      if (draft.expiresAt <= now) drafts.delete(token);
    }
  }

  function target(input: { providerId?: string; draftToken?: string }): ProviderConfig {
    pruneDrafts();
    if (input.draftToken) {
      const provider = drafts.get(input.draftToken)?.provider;
      if (!provider) throw new Error("provider draft token is invalid or expired");
      return provider;
    }
    const provider = input.providerId ? context.config().providers[input.providerId] : undefined;
    if (!provider) throw new Error("unknown provider");
    return provider;
  }

  return {
    clearDrafts: () => drafts.clear(),
    inspectProvider: (baseUrl) => inspectProviderGateway(baseUrl),
    discover: (input) => discoverProvider(context.cwd, input),
    catalogStatus: () => catalogStatus(context.cwd),
    catalogSync: () => syncCatalog(context.cwd),
    testWebSearch: (input) => runWebSearchTest(input, context.config(), context.cwd),
    imageModels: (command) => imageModels(command, context.config(), context.cwd),
    async modelMetadata(input) {
      const definition = target(input);
      let apiKey: string | undefined;
      const warnings: string[] = [];
      try {
        apiKey = resolveApiKey(input.providerId ?? input.draftToken ?? "metadata", definition);
      } catch (error) {
        warnings.push(redactProviderError(error, definition));
      }
      const result = await modelMetadata(
        context.cwd,
        definition,
        input.model,
        apiKey,
        input.refresh,
      );
      return {
        ...result,
        warnings: [
          ...warnings,
          ...result.warnings.map((warning) => redactProviderError(warning, definition)),
        ],
      };
    },
    async test(input) {
      pruneDrafts();
      const config = context.config();
      let definition: ProviderConfig | undefined;
      if (input.draftToken) {
        definition = drafts.get(input.draftToken)?.provider;
        if (!definition) throw new Error("provider draft token is invalid or expired");
      } else if (input.providerId) {
        definition = config.providers[input.providerId];
        if (!definition) throw new Error(`unknown provider: ${input.providerId}`);
      }
      if (!definition) throw new Error("providerId or draftToken is required");
      const result = await testProvider(
        definition,
        input.model,
        input.providerId ?? input.draftToken,
      );
      return result.ok
        ? result
        : { ...result, message: redactProviderError(result.message, definition) };
    },
    registerDraft(input) {
      pruneDrafts();
      const provider = draftProviderConfig(input.provider, context.config(), input.providerId);
      const draftToken = randomUUID();
      drafts.set(draftToken, { provider, expiresAt: Date.now() + DRAFT_TTL_MS });
      return { draftToken };
    },
    async catalogList(): Promise<CatalogSummary[]> {
      const providers = await catalogProviders(context.cwd);
      return providers.map((entry) => ({
        id: entry.id,
        name: entry.name,
        protocol: entry.protocol,
        baseUrl: entry.baseUrl,
        ...(entry.apiKeyEnv ? { apiKeyEnv: entry.apiKeyEnv } : {}),
        modelCount: Object.keys(entry.models).length,
      }));
    },
    async catalogProvider(id) {
      const providers = await catalogProviders(context.cwd);
      const found = providers.find((entry) => entry.id === id);
      return found ? { ...found, models: found.models } : undefined;
    },
    async probeModel(id, model) {
      const config = structuredClone(context.config());
      const definition = config.providers[id];
      if (!definition) throw new Error(`unknown provider: ${id}`);
      const probed = await probeModel(definition, model);
      const result = probed.error
        ? { ...probed, error: redactProviderError(probed.error, definition) }
        : probed;
      const current = definition.models[model];
      definition.models[model] = {
        ...(current ?? { name: formatModelName(model) }),
        verified: verifiedEntry(result),
      };
      await context.commit(config);
      return { result, info: context.info() };
    },
    async actualizeProvider(id) {
      const config = context.config();
      const current = config.providers[id];
      if (!current) throw new Error(`unknown provider: ${id}`);
      const apiKey = resolveApiKey(id, current);
      await syncCatalog(context.cwd);
      const isMultiProtocol =
        Boolean(current.protocolBaseUrls && Object.keys(current.protocolBaseUrls).length > 1) ||
        Object.values(current.models).some(
          (entry) => entry.protocol && entry.protocol !== current.protocol,
        );
      const result: Pick<DiscoverResult, "models" | "warnings" | "protocolBaseUrls"> =
        current.signIn
          ? { models: await fetchChatGptModels(new AbortController().signal), warnings: [] }
          : await discoverProvider(context.cwd, {
              protocol: isMultiProtocol ? "auto" : current.protocol,
              baseUrl: current.baseUrl,
              ...(apiKey ? { apiKey } : {}),
              headers: current.headers,
              ...(current.proxy ? { proxy: current.proxy } : {}),
              ...(current.transportTimeoutMs
                ? { transportTimeoutMs: current.transportTimeoutMs }
                : {}),
            });
      const discovered = result.models;
      const modelIds = Object.keys(discovered);
      if (modelIds.length === 0) {
        throw new Error("Provider returned no models; changes were not applied.");
      }
      const next = structuredClone(config);
      const definition = next.providers[id];
      if (!definition) throw new Error(`unknown provider: ${id}`);
      if (result.protocolBaseUrls && Object.keys(result.protocolBaseUrls).length > 0) {
        definition.protocolBaseUrls = result.protocolBaseUrls;
      }
      const merged = actualizeModels(definition.models, discovered);
      const active = id === next.provider;
      definition.models = merged.models;
      definition.modelMetadataBaseline = structuredClone(discovered);
      const warnings = [...result.warnings, ...reconcileProviderModels(next, id)];
      const removed = merged.removed;
      const probedModel = active
        ? next.model
        : (pickFallbackModel(definition.models) ?? (modelIds[0] as string));
      let probe: ProbeResult;
      try {
        probe = await probeModel(definition, probedModel);
      } catch (error) {
        probe = {
          text: false,
          tools: false,
          latencyMs: 0,
          error: redactProviderError(error, definition),
        };
      }
      if (probe.error) probe.error = redactProviderError(probe.error, definition);
      definition.models[probedModel] = {
        ...(definition.models[probedModel] ?? { name: formatModelName(probedModel) }),
        verified: verifiedEntry(probe),
      };
      await context.commit(next);
      return {
        providerId: id,
        modelMetadataBaseline: definition.modelMetadataBaseline,
        info: context.info(),
        models: modelIds.length,
        added: merged.added,
        updated: merged.updated.map((entry) => entry.id),
        removed,
        warnings,
        probedModel,
        probe,
      };
    },
  };
}

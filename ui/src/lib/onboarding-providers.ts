import { cleanProviderBaseUrl } from "../../../shared/provider-url";
import { formatModelName } from "./model-name";
import { mergeModels, providerWithBaseUrl, uniqueProviderId } from "./settings/provider-draft";
import { clone, emptyProvider, hostName } from "./settings-utils";
import type {
  AgentInfo,
  DiscoverResult,
  HarnessSettings,
  ModelInfo,
  ProviderProtocol,
  ProviderSettings,
} from "./types";

export interface FeaturedProvider {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  apiKeyEnv?: string;
  keyPlaceholder?: string;
  local?: boolean;
}

export const FEATURED_PROVIDERS: readonly FeaturedProvider[] = [
  {
    id: "openai",
    name: "OpenAI",
    protocol: "openai-responses",
    baseUrl: "https://api.openai.com/v1",
    apiKeyEnv: "OPENAI_API_KEY",
    keyPlaceholder: "sk-...",
  },
  {
    id: "anthropic",
    name: "Anthropic",
    protocol: "anthropic-messages",
    baseUrl: "https://api.anthropic.com",
    apiKeyEnv: "ANTHROPIC_API_KEY",
    keyPlaceholder: "sk-ant-...",
  },
  {
    id: "google",
    name: "Google Gemini",
    protocol: "gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
    apiKeyEnv: "GEMINI_API_KEY",
    keyPlaceholder: "AIza...",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    protocol: "openai-chat",
    baseUrl: "https://openrouter.ai/api/v1",
    apiKeyEnv: "OPENROUTER_API_KEY",
    keyPlaceholder: "sk-or-...",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    protocol: "openai-chat",
    baseUrl: "https://api.deepseek.com",
    apiKeyEnv: "DEEPSEEK_API_KEY",
    keyPlaceholder: "sk-...",
  },
  {
    id: "ollama",
    name: "Ollama",
    protocol: "openai-chat",
    baseUrl: "http://127.0.0.1:11434/v1",
    local: true,
  },
];

export interface CustomOnboardingDraft {
  baseUrl: string;
  apiKey: string;
  protocol: ProviderProtocol | "auto";
  model: string;
  discovered: DiscoverResult | null;
}

export function isLocalUrl(baseUrl: string): boolean {
  try {
    const host = new URL(baseUrl).hostname;
    return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
  } catch {
    return false;
  }
}

export function hasConnectedProvider(config: HarnessSettings, info: AgentInfo): boolean {
  if (info.providers.some((provider) => provider.apiKeySet)) return true;
  const active = config.providers[config.provider];
  if (!active) return false;
  return isLocalUrl(active.baseUrl) && Object.keys(active.models).length > 0;
}

export function pickDefaultModel(models: Record<string, ModelInfo>, current?: string): string {
  if (current && models[current] && !models[current]?.disabled) return current;
  const entries = Object.entries(models).filter(([, model]) => !model.disabled);
  const withTools = entries.find(([, model]) => model.tools !== false);
  return withTools?.[0] ?? entries[0]?.[0] ?? Object.keys(models)[0] ?? "";
}

export function applyCustomOnboardingProvider(
  target: HarnessSettings,
  custom: CustomOnboardingDraft,
): void {
  const cleaned = cleanProviderBaseUrl(custom.baseUrl);
  const baseUrl =
    custom.discovered?.baseUrl ?? (cleaned.ok ? cleaned.baseUrl : custom.baseUrl.trim());
  if (!baseUrl) return;
  const protocol =
    custom.discovered?.protocol ??
    (custom.protocol === "auto"
      ? ((cleaned.ok ? cleaned.hintedProtocol : undefined) ?? "openai-chat")
      : custom.protocol);
  const discoveredModels = custom.discovered?.models ?? {};
  const manualId = custom.model.trim();
  const models: Record<string, ModelInfo> =
    Object.keys(discoveredModels).length > 0
      ? clone(discoveredModels)
      : manualId
        ? { [manualId]: { name: formatModelName(manualId), tools: true } }
        : {};
  const sameUrl = providerWithBaseUrl(target, baseUrl);
  const apiKey = custom.apiKey.trim();
  if (sameUrl && target.providers[sameUrl]) {
    const current = target.providers[sameUrl];
    mergeModels(current, models, sameUrl);
    if (custom.discovered?.protocolBaseUrls) {
      current.protocolBaseUrls = {
        ...current.protocolBaseUrls,
        ...custom.discovered.protocolBaseUrls,
      };
    }
    if (apiKey) current.apiKey = apiKey;
    target.provider = sameUrl;
    target.model = manualId || pickDefaultModel(current.models);
    return;
  }
  const name = custom.discovered?.providerName || hostName(baseUrl);
  const id = uniqueProviderId(target, custom.discovered?.providerId ?? name);
  const entry: ProviderSettings = {
    ...emptyProvider(protocol, baseUrl),
    name,
    ...(custom.discovered?.protocolBaseUrls
      ? { protocolBaseUrls: clone(custom.discovered.protocolBaseUrls) }
      : {}),
    ...(apiKey ? { apiKey } : {}),
    models,
    ...(Object.keys(discoveredModels).length > 0
      ? { modelMetadataBaseline: clone(discoveredModels) }
      : {}),
  };
  target.providers[id] = entry;
  target.provider = id;
  target.model = manualId || pickDefaultModel(models);
}

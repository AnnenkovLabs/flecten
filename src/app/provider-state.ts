import type { HarnessConfig, ModelConfig, ProviderConfig } from "../config/schema";
import type { Usage } from "../core/types";
import { MissingKeyError } from "../errors";
import { findCatalogModel, formatModelName } from "../providers/catalog";
import { chatGptPool } from "../providers/chatgpt/pool";
import { keepsCacheOnEffortChange } from "../providers/effort-cache";
import type { ModelProvider } from "../providers/types";
import { redactProviderError } from "./provider-secrets";

export type ProviderKeySource = "command" | "stored" | "env" | "none";

export interface ProviderView {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKeyEnv?: string;
  apiKeySet: boolean;
  keySource: ProviderKeySource;
  headersSet: boolean;
  headersCount: number;
  authCommandSet: boolean;
  /** Set when the provider is used through a signed-in account instead of a key. */
  signIn?: ProviderConfig["signIn"];
  models: Record<string, ModelConfig & { keepsCacheOnEffortChange?: boolean }>;
  active: boolean;
}

export function gitBranch(cwd: string): string {
  try {
    const result = Bun.spawnSync(["git", "rev-parse", "--abbrev-ref", "HEAD"], { cwd });
    if (!result.success) return "";
    return result.stdout.toString().trim();
  } catch {
    return "";
  }
}

export function describeProviderError(
  error: unknown,
  provider: string,
  definition?: ProviderConfig,
): string {
  if (error instanceof MissingKeyError) {
    return redactProviderError(
      `Provider "${provider}" requires ${error.env}. Set the environment variable or enter an API key in Settings.`,
      definition,
    );
  }
  return redactProviderError(error instanceof Error ? error.message : String(error), definition);
}

export function unconfiguredProvider(error: unknown, model: string): ModelProvider {
  const failure = error instanceof Error ? error : new Error(String(error));
  return {
    id: "unconfigured",
    model,
    stream() {
      throw failure;
    },
  };
}

export function modelOf(
  config: HarnessConfig,
  providerId = config.provider,
  model = config.model,
): ModelConfig | undefined {
  return config.providers[providerId]?.models[model];
}

export function contextWindow(config: HarnessConfig): number {
  const model = modelOf(config);
  return model?.context ?? config.context.window;
}

export function maxOutputTokens(config: HarnessConfig): number {
  const provider = config.providers[config.provider];
  const model = modelOf(config);
  const values = [config.maxOutputTokens, model?.output, provider?.maxOutputTokens].filter(
    (value): value is number => typeof value === "number" && value > 0,
  );
  // ponytail: unknown models use 16K until catalog sync or custom model limits provide output.
  const output = values.length > 0 ? Math.min(...values) : 16_384;
  return Math.min(output, Math.max(1, contextWindow(config) - 1));
}

/** Reserve working reply space; the native output limit is a ceiling, not preallocated context. */
export function modelContext(config: HarnessConfig): HarnessConfig["context"] {
  const window = contextWindow(config);
  return {
    ...config.context,
    window,
    reserve: Math.min(window - 1, config.context.reserve),
  };
}

export function providerView(
  id: string,
  definition: ProviderConfig,
  active: boolean,
  activeModel: string,
): ProviderView {
  const envValue = definition.apiKeyEnv ? process.env[definition.apiKeyEnv]?.trim() : undefined;
  const authCommandSet = Boolean(definition.auth?.command);
  const signedIn = definition.signIn ? chatGptPool.signedIn() : undefined;
  const keySource: ProviderKeySource =
    signedIn !== undefined
      ? signedIn
        ? "stored"
        : "none"
      : envValue
        ? "env"
        : authCommandSet
          ? "command"
          : definition.apiKey
            ? "stored"
            : "none";
  const models: ProviderView["models"] = { ...definition.models };
  if (active && !models[activeModel]) {
    models[activeModel] = { name: formatModelName(activeModel) };
  }
  for (const [key, model] of Object.entries(models)) {
    const protocol = model.protocol ?? definition.protocol;
    const keeps = keepsCacheOnEffortChange({
      protocol,
      baseUrl: definition.protocolBaseUrls?.[protocol] ?? definition.baseUrl,
      modelId: model.apiId ?? key,
      model,
      thinking: definition.thinking,
    });
    if (keeps) models[key] = { ...model, keepsCacheOnEffortChange: true };
  }
  const headersCount = Object.keys(definition.headers).length;
  return {
    id,
    name: definition.name ?? formatModelName(id),
    protocol: definition.protocol,
    baseUrl: definition.baseUrl,
    ...(definition.apiKeyEnv ? { apiKeyEnv: definition.apiKeyEnv } : {}),
    apiKeySet: keySource !== "none",
    keySource,
    headersSet: headersCount > 0,
    headersCount,
    authCommandSet,
    ...(definition.signIn ? { signIn: definition.signIn } : {}),
    models,
    active,
  };
}

export interface ProviderTestTarget {
  model: string;
  providerId?: string;
  draftToken?: string;
}

const PROVIDER_TEST_FIELDS = new Set(["type", "requestId", "providerId", "model", "draftToken"]);

export function parseProviderTestCommand(command: Record<string, unknown>): ProviderTestTarget {
  for (const key of Object.keys(command)) {
    if (!PROVIDER_TEST_FIELDS.has(key)) {
      throw new Error(`provider.test does not accept "${key}"; use providerId or draftToken`);
    }
  }
  if (typeof command.model !== "string" || command.model.trim().length === 0) {
    throw new Error("model is required");
  }
  if (command.providerId !== undefined && typeof command.providerId !== "string") {
    throw new Error("providerId must be a string");
  }
  if (command.draftToken !== undefined && typeof command.draftToken !== "string") {
    throw new Error("draftToken must be a string");
  }
  const providerId =
    typeof command.providerId === "string" && command.providerId.length > 0
      ? command.providerId
      : undefined;
  const draftToken =
    typeof command.draftToken === "string" && command.draftToken.length > 0
      ? command.draftToken
      : undefined;
  if (!providerId && !draftToken) throw new Error("providerId or draftToken is required");
  if (providerId && draftToken) throw new Error("use providerId or draftToken, not both");
  return {
    model: command.model,
    ...(providerId ? { providerId } : {}),
    ...(draftToken ? { draftToken } : {}),
  };
}

export function costOf(
  usage: Usage,
  model: ModelConfig | undefined,
  variant?: string,
): number | undefined {
  const cost = (variant ? model?.variants?.[variant]?.cost : undefined) ?? model?.cost;
  if (!cost) return undefined;
  const cached = Math.min(usage.cached, usage.input);
  const cacheWrite = Math.min(usage.cacheWrite ?? 0, Math.max(0, usage.input - cached));
  const input = Math.max(0, usage.input - cached - cacheWrite);
  const cacheRate = cost.cacheRead ?? cost.input;
  const value =
    (input / 1_000_000) * cost.input +
    (cached / 1_000_000) * cacheRate +
    (cacheWrite / 1_000_000) * (cost.cacheWrite ?? cost.input) +
    (usage.output / 1_000_000) * cost.output;
  return value;
}

export async function hydrateActiveModel(config: HarnessConfig, cwd: string): Promise<void> {
  const definition = config.providers[config.provider];
  // API prices and limits do not apply to a subscription.
  if (!definition || definition.signIn) return;
  const current = definition.models[config.model];
  if (current?.context && current.output && current.reasoning !== undefined) return;
  const known = await findCatalogModel(cwd, config.model, definition.baseUrl);
  if (!known) return;
  definition.models[config.model] = { ...known, ...current, name: current?.name ?? known.name };
  definition.modelMetadataBaseline = {
    ...definition.modelMetadataBaseline,
    [config.model]: structuredClone(known),
  };
}

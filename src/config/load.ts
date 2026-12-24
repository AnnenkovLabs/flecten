import { existsSync } from "node:fs";
import { realpath } from "node:fs/promises";
import { dirname, join } from "node:path";
import { productEnv } from "../../shared/environment.cjs";
import { imageSecretKey, imageServiceAddress } from "../../shared/image-generation";
import {
  WEB_SEARCH_PROVIDER_IDS,
  webSearchProviderMeta,
  webSearchSecretKey,
} from "../../shared/web-search";
import { isReasoningEffort } from "../core/types/reasoning";
import { HarnessError } from "../errors";
import { atomicWrite } from "../util/atomic";
import { migrateDataDirectory } from "./data-directory";
import { defaultConfig } from "./defaults";
import { hasMcpSecrets, mcpSecretName, restoreMcpSecrets, takeMcpSecrets } from "./mcp-secrets";
import { migrateConfig } from "./migrate";
import { profilePath } from "./profile";
import {
  bindProviderCredential,
  bindServiceCredential,
  readProviderCredential,
  readServiceCredential,
} from "./provider-credential";
import {
  CONFIG_SCHEMA_VERSION,
  type HarnessConfig,
  HarnessConfigSchema,
  type ProviderConfig,
  ProviderConfigSchema,
} from "./schema";
import { loadSecrets, type Secrets, saveSecrets, withFileLock } from "./secrets";

export const CONFIG_FILE = "flecten.config.json";

export function configPath(cwd: string, explicitPath?: string): string {
  return profilePath(explicitPath) ?? projectConfigPath(cwd, explicitPath);
}

function projectConfigPath(cwd: string, explicitPath?: string): string {
  const selected = explicitPath ?? (productEnv("CONFIG")?.trim() || undefined);
  if (selected) return selected;
  const preferred = join(cwd, CONFIG_FILE);
  const legacy = join(cwd, "liquid.config.json");
  return !existsSync(preferred) && existsSync(legacy) ? legacy : preferred;
}

type ConfigIssue = {
  code: string;
  keys?: string[];
  path: readonly PropertyKey[];
  message: string;
};

function describeConfigIssue(issue: ConfigIssue): string {
  if (issue.code === "unrecognized_keys" && issue.keys?.length) {
    return `unknown top-level config key(s) ${issue.keys.map((key) => `"${key}"`).join(", ")}; remove or migrate the config to schemaVersion ${CONFIG_SCHEMA_VERSION}`;
  }
  const path = issue.path.map(String).join(".");
  return path ? `${path} ${issue.message}` : issue.message;
}

function mergeProvider(base: ProviderConfig, override: ProviderConfig): ProviderConfig {
  return {
    ...base,
    ...override,
    headers: { ...base.headers, ...override.headers },
    models: { ...base.models, ...override.models },
  };
}

function mergeProviders(
  base: Record<string, ProviderConfig>,
  override: Record<string, ProviderConfig> | undefined,
): Record<string, ProviderConfig> {
  if (!override) return base;
  const merged: Record<string, ProviderConfig> = { ...base };
  for (const [id, provider] of Object.entries(override)) {
    merged[id] = merged[id] ? mergeProvider(merged[id], provider) : provider;
  }
  return merged;
}

export function inferProvider(model: string): string | undefined {
  const id = model.toLowerCase();
  if (id.startsWith("claude")) return "anthropic";
  if (
    id.startsWith("gpt") ||
    id.startsWith("o1") ||
    id.startsWith("o3") ||
    id.startsWith("o4") ||
    id.includes("codex")
  ) {
    return "openai";
  }
  if (id.startsWith("gemini")) return "google";
  if (id.startsWith("deepseek")) return "deepseek";
  if (id.startsWith("kimi") || id.startsWith("moonshot")) return "moonshotai";
  if (id.startsWith("glm")) return "zai";
  if (id.startsWith("qwen")) return "alibaba";
  if (id.startsWith("llama") || id.startsWith("whisper")) return "groq";
  return undefined;
}

export async function loadConfig(cwd: string, explicitPath?: string): Promise<HarnessConfig> {
  migrateDataDirectory(cwd);
  const profile = profilePath(explicitPath);
  if (!profile) return loadConfigFile(cwd, explicitPath);
  const directory = dirname(profile);
  migrateDataDirectory(directory);
  if (!existsSync(profile)) {
    await withFileLock(`${profile}.lock`, async () => {
      if (existsSync(profile)) return;
      // Import existing settings once. Project files never override the global profile afterward.
      const existing = await loadConfigFile(cwd, undefined, false);
      await saveConfigFileUnlocked(directory, existing, { path: profile });
    });
  }
  return loadConfigFile(directory, profile);
}

async function loadConfigFile(
  cwd: string,
  explicitPath?: string,
  environment = true,
): Promise<HarnessConfig> {
  const defaults = defaultConfig();
  const selectedPath = explicitPath ?? (productEnv("CONFIG")?.trim() || undefined);
  const path = projectConfigPath(cwd, explicitPath);
  const file = Bun.file(path);
  let input: unknown = {};

  const exists = await file.exists();
  if (!exists) {
    if (selectedPath) {
      throw new HarnessError("invalid_input", `config not found: ${path}`);
    }
  } else {
    try {
      input = await file.json();
    } catch (error) {
      throw new HarnessError("invalid_input", `cannot parse ${path}`, { cause: error });
    }
  }

  input = migrateConfig(input);
  const parsed = HarnessConfigSchema.safeParse(input);
  if (!parsed.success) {
    throw new HarnessError(
      "invalid_input",
      `invalid ${path}: ${parsed.error.issues.map(describeConfigIssue).join("; ")}`,
    );
  }

  const explicit = parsed.data;
  const envProvider = environment ? productEnv("PROVIDER")?.trim() : undefined;
  const envModel = environment ? productEnv("MODEL")?.trim() : undefined;
  const envBaseUrl = environment ? productEnv("BASE_URL")?.trim() : undefined;
  const envApiKey = environment ? productEnv("API_KEY")?.trim() : undefined;
  const envReasoning = environment ? productEnv("REASONING")?.trim() : undefined;
  const fileProviderSet =
    typeof input === "object" &&
    input !== null &&
    "provider" in input &&
    typeof input.provider === "string";
  const inferredModelProvider =
    !envProvider && (envModel || !fileProviderSet)
      ? inferProvider(envModel ?? explicit.model)
      : undefined;

  const config: HarnessConfig = {
    ...defaults,
    ...explicit,
    onboarding: explicit.onboarding ?? defaults.onboarding,
    providers: explicit.useDefaults
      ? mergeProviders(defaults.providers, explicit.providers)
      : explicit.providers,
    context: { ...defaults.context, ...explicit.context },
    loop: { ...defaults.loop, ...explicit.loop },
    tools: { ...defaults.tools, ...explicit.tools },
    mcp: { servers: explicit.mcp.servers },
    hooks: explicit.hooks,
    provider: envProvider ?? inferredModelProvider ?? explicit.provider,
    model: envModel ?? explicit.model,
    ...(envReasoning && isReasoningEffort(envReasoning) ? { reasoning: envReasoning } : {}),
  };

  if (envBaseUrl) {
    const existingProvider = config.providers[config.provider];
    if (existingProvider) {
      existingProvider.baseUrl = envBaseUrl;
    } else {
      config.providers[config.provider] = ProviderConfigSchema.parse({
        protocol: "openai-chat",
        baseUrl: envBaseUrl,
        ...(envApiKey ? { apiKey: envApiKey } : {}),
      });
    }
  }
  if (envApiKey && config.providers[config.provider]) {
    const target = config.providers[config.provider];
    if (target) {
      target.apiKey = envApiKey;
      delete target.apiKeyEnv;
    }
  }

  const secretNames = [
    ...Object.keys(config.providers),
    ...WEB_SEARCH_PROVIDER_IDS.map(webSearchSecretKey),
    ...Object.keys(config.images?.services ?? {}).map(imageSecretKey),
    ...Object.entries(config.mcp.servers)
      .filter(([, server]) => hasMcpSecrets(server))
      .map(([id]) => mcpSecretName(id)),
  ];
  const secrets = await loadSecrets(cwd, secretNames);
  for (const [id, provider] of Object.entries(config.providers)) {
    const key = readProviderCredential(provider, secrets[id]);
    if (!provider.apiKey && key) provider.apiKey = key;
  }
  for (const id of WEB_SEARCH_PROVIDER_IDS) {
    const stored = secrets[webSearchSecretKey(id)];
    const entry = config.webSearch?.providers[id];
    if (!stored && !entry) continue;
    const baseUrl = entry?.baseUrl ?? webSearchProviderMeta(id).defaultBaseUrl;
    const key = readServiceCredential("web-search", id, baseUrl, entry?.proxy, stored);
    if (key && !entry?.apiKey) {
      if (!config.webSearch) {
        config.webSearch = {
          provider: "duckduckgo",
          fallback: "duckduckgo",
          maxResults: 8,
          timeoutMs: 15_000,
          depth: "balanced",
          freshness: "any",
          safeSearch: "moderate",
          includeAnswer: true,
          includeContent: false,
          allowedDomains: [],
          blockedDomains: [],
          providers: {},
        };
      }
      config.webSearch.providers[id] = { ...(entry ?? { headers: {} }), apiKey: key };
    }
  }

  for (const [id, entry] of Object.entries(config.images?.services ?? {})) {
    const key = readServiceCredential(
      "images",
      id,
      imageServiceAddress(id, entry),
      entry.proxy,
      secrets[imageSecretKey(id)],
    );
    if (key && !entry.apiKey) entry.apiKey = key;
  }

  for (const [id, server] of Object.entries(config.mcp.servers))
    restoreMcpSecrets(server, secrets[mcpSecretName(id)]);

  if (!config.providers[config.provider]) {
    throw new HarnessError(
      "invalid_input",
      `provider "${config.provider}" is not configured; known: ${Object.keys(config.providers).join(", ")}`,
    );
  }

  return config;
}

export async function saveConfig(
  cwd: string,
  config: HarnessConfig,
  options: { clearSecrets?: string[]; path?: string; signal?: AbortSignal } = {},
): Promise<string> {
  const profile = profilePath(options.path);
  if (!profile) return saveConfigFile(cwd, config, options);
  return saveConfigFile(dirname(profile), config, { ...options, path: profile });
}

async function saveConfigFile(
  cwd: string,
  config: HarnessConfig,
  options: { clearSecrets?: string[]; path?: string; signal?: AbortSignal } = {},
): Promise<string> {
  options.signal?.throwIfAborted();
  const path = projectConfigPath(cwd, options.path);
  const target = await realpath(path).catch(() => path);
  return withFileLock(
    `${target}.lock`,
    () => saveConfigFileUnlocked(cwd, config, { ...options, path }),
    options.signal,
  );
}

async function saveConfigFileUnlocked(
  cwd: string,
  config: HarnessConfig,
  options: { clearSecrets?: string[]; path?: string; signal?: AbortSignal } = {},
): Promise<string> {
  options.signal?.throwIfAborted();
  const path = projectConfigPath(cwd, options.path);
  const parsed = HarnessConfigSchema.parse(config);
  parsed.schemaVersion = CONFIG_SCHEMA_VERSION;
  const secrets: Secrets = {};
  const cleared = new Set(options.clearSecrets ?? []);
  for (const [id, provider] of Object.entries(parsed.providers)) {
    if (cleared.has(id)) {
      delete provider.apiKey;
      continue;
    }
    if (provider.apiKey) {
      secrets[id] = bindProviderCredential(provider, provider.apiKey);
      delete provider.apiKey;
    }
  }
  for (const id of WEB_SEARCH_PROVIDER_IDS) {
    const secretName = webSearchSecretKey(id);
    const entry = parsed.webSearch?.providers[id];
    if (cleared.has(secretName)) {
      if (entry) delete entry.apiKey;
      continue;
    }
    if (entry?.apiKey) {
      const baseUrl = entry.baseUrl ?? webSearchProviderMeta(id).defaultBaseUrl;
      secrets[secretName] = bindServiceCredential(
        "web-search",
        id,
        baseUrl,
        entry.proxy,
        entry.apiKey,
      );
      delete entry.apiKey;
    }
  }
  for (const [id, entry] of Object.entries(parsed.images?.services ?? {})) {
    const secretName = imageSecretKey(id);
    if (entry.apiKey && !cleared.has(secretName))
      secrets[secretName] = bindServiceCredential(
        "images",
        id,
        imageServiceAddress(id, entry),
        entry.proxy,
        entry.apiKey,
      );
    delete entry.apiKey;
  }
  for (const [id, server] of Object.entries(parsed.mcp.servers)) {
    const stored = takeMcpSecrets(server);
    if (stored) secrets[mcpSecretName(id)] = stored;
  }
  await saveSecrets(cwd, secrets, { deletes: [...cleared] });
  // A symlinked config (dotfiles) keeps its link: the target file is replaced, not the link.
  const target = await realpath(path).catch(() => path);
  await atomicWrite(target, `${JSON.stringify(parsed, null, 2)}\n`, 0o600, options.signal);
  return path;
}

export function providerConfig(config: HarnessConfig, name = config.provider): ProviderConfig {
  const provider = config.providers[name];
  if (!provider) {
    throw new HarnessError(
      "invalid_input",
      `provider "${name}" is not configured; known: ${Object.keys(config.providers).join(", ")}`,
    );
  }
  return provider;
}

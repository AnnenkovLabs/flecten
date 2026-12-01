import { cleanProviderBaseUrl } from "../../../../shared/provider-url";
import {
  defaultWebSearchConfig,
  WEB_SEARCH_PROVIDERS,
  type WebSearchCategory,
  type WebSearchConfig,
  type WebSearchProviderConfig,
  type WebSearchProviderId,
  type WebSearchProviderInfo,
  type WebSearchProviderMeta,
  type WebSearchTestResult,
  webSearchProviderMeta,
  webSearchSecretKey,
} from "../../../../shared/web-search";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import type { AgentEvent, AgentInfo, HarnessSettings } from "../types";
import { numberIssue, prepareSettingsForSave } from "./validation";

type Response = Extract<AgentEvent, { type: "response" }>;

export function isValidEnvVarName(value: string): boolean {
  if (value.length === 0) return false;
  const first = value.charCodeAt(0);
  const firstOk = (first >= 65 && first <= 90) || (first >= 97 && first <= 122) || first === 95;
  if (!firstOk) return false;
  for (let i = 1; i < value.length; i++) {
    const code = value.charCodeAt(i);
    const ok =
      (code >= 65 && code <= 90) ||
      (code >= 97 && code <= 122) ||
      (code >= 48 && code <= 57) ||
      code === 95;
    if (!ok) return false;
  }
  return true;
}

export function ensureWebSearchConfig(settings: HarnessSettings): WebSearchConfig {
  settings.webSearch ??= defaultWebSearchConfig();
  return settings.webSearch;
}

export function ensureWebSearchProviderEntry(
  settings: HarnessSettings,
  id: WebSearchProviderId,
): WebSearchProviderConfig {
  const ws = ensureWebSearchConfig(settings);
  const entry = ws.providers[id] ?? { headers: {} };
  ws.providers[id] = entry;
  return entry;
}

export async function runSettingsWebSearchTest(
  settingsDraft: HarnessSettings | null,
  baseline: HarnessSettings | null,
  providerId: WebSearchProviderId,
  query?: string,
): Promise<WebSearchTestResult> {
  try {
    const cleaned = settingsDraft
      ? prepareSettingsForSave(settingsDraft, baseline).config
      : undefined;
    const response = await requestAgent<Response>(
      {
        type: "websearch.test",
        providerId,
        ...(query === undefined ? {} : { query }),
        ...(cleaned?.webSearch === undefined ? {} : { config: cleaned.webSearch }),
      },
      30_000,
    );
    return response.result as WebSearchTestResult;
  } catch (error) {
    return {
      ok: false,
      provider: providerId,
      message: error instanceof Error ? error.message : String(error),
      latencyMs: 0,
      count: 0,
    };
  }
}

export function toggleWebSearchKeyClear(
  settingsDraft: HarnessSettings | null,
  clearApiKeys: string[],
  id: WebSearchProviderId,
): string[] {
  const key = webSearchSecretKey(id);
  const next = clearApiKeys.includes(key)
    ? clearApiKeys.filter((entry) => entry !== key)
    : [...clearApiKeys, key];
  const entry = settingsDraft?.webSearch?.providers[id];
  if (entry && next.includes(key)) delete entry.apiKey;
  return next;
}

export function filterWebSearchProviders(
  search: string,
  category?: WebSearchCategory,
): WebSearchProviderMeta[] {
  const q = search.trim().toLowerCase();
  return WEB_SEARCH_PROVIDERS.filter((meta) => {
    if (category && meta.category !== category) return false;
    if (!q) return true;
    return (
      meta.name.toLowerCase().includes(q) ||
      meta.id.toLowerCase().includes(q) ||
      meta.defaultBaseUrl.toLowerCase().includes(q)
    );
  });
}

export function webSearchInfoOf(
  info: AgentInfo | null,
  id: WebSearchProviderId,
): WebSearchProviderInfo | undefined {
  return info?.webSearch?.providers.find((entry) => entry.id === id);
}

export function webSearchKeyState(
  settings: HarnessSettings | null,
  info: AgentInfo | null,
  id: WebSearchProviderId,
  clearApiKeys: readonly string[],
): "set" | "new" | "none" {
  if (clearApiKeys.includes(webSearchSecretKey(id))) return "none";
  const entry = settings?.webSearch?.providers[id];
  if (entry?.apiKey) return "new";
  if (webSearchInfoOf(info, id)?.apiKeySet) return "set";
  return "none";
}

export function webSearchStatusLabel(
  id: WebSearchProviderId,
  settings: HarnessSettings | null,
  info: AgentInfo | null,
  clearApiKeys: readonly string[],
): string {
  const keyState = webSearchKeyState(settings, info, id, clearApiKeys);
  const providerInfo = webSearchInfoOf(info, id);
  if (keyState === "new") return t("New key");
  if (providerInfo?.keySource === "env") return t("Env key");
  if (keyState === "set") return t("Key saved");
  if (id === "duckduckgo") return t("Built-in");
  if (id === "jina" || id === "searxng") return t("Optional key");
  return t("Not configured");
}

export function webSearchUrlError(baseUrl: string | undefined, required = false): string {
  const raw = (baseUrl ?? "").trim();
  if (!raw) {
    return required ? t("Enter an API address.") : "";
  }
  const cleaned = cleanProviderBaseUrl(raw);
  if (cleaned.ok) return "";
  return cleaned.error === "unsupported_scheme"
    ? t("Only http and https are supported.")
    : t("Full URL, for example https://api.example.com/v1.");
}

export function webSearchIssue(config: HarnessSettings): string {
  const ws = config.webSearch;
  if (!ws) return "";
  const maxIssue = numberIssue(ws.maxResults, 1, 20);
  if (maxIssue) return `${t("Default results")}: ${maxIssue}`;
  const timeoutIssue = numberIssue(ws.timeoutMs, 1000, 120_000);
  if (timeoutIssue) return `${t("Request timeout, ms")}: ${timeoutIssue}`;
  for (const [rawId, entry] of Object.entries(ws.providers)) {
    if (!entry) continue;
    const meta = webSearchProviderMeta(rawId as WebSearchProviderId);
    const urlErr = webSearchUrlError(entry.baseUrl, false);
    if (urlErr) return `${meta.name}: ${urlErr}`;
    const entryTimeout = numberIssue(entry.timeoutMs, 1000, 120_000);
    if (entryTimeout) return `${meta.name}: ${entryTimeout}`;
    if (entry.maxResults !== undefined) {
      const cap = meta.options.maxResults?.max ?? 20;
      const countErr = numberIssue(entry.maxResults, 1, cap);
      if (countErr) return `${meta.name}: ${countErr}`;
    }
    const envName = entry.apiKeyEnv?.trim();
    if (envName && !isValidEnvVarName(envName)) {
      return `${meta.name}: ${t("Variable name: Latin letters, numbers, and underscores.")}`;
    }
  }
  const activeMeta = webSearchProviderMeta(ws.provider);
  const activeEntry = ws.providers[ws.provider];
  if (activeMeta.id === "custom" && !(activeEntry?.baseUrl?.trim() || activeMeta.defaultBaseUrl)) {
    return `${activeMeta.name}: ${t("Enter an API address.")}`;
  }
  return "";
}

export function cleanWebSearchSettings(ws: WebSearchConfig | undefined): void {
  if (!ws) return;
  if (ws.language?.trim() === "") delete ws.language;
  if (ws.region?.trim() === "") delete ws.region;
  ws.allowedDomains = ws.allowedDomains.map((d) => d.trim()).filter(Boolean);
  ws.blockedDomains = ws.blockedDomains.map((d) => d.trim()).filter(Boolean);
  for (const [rawId, entry] of Object.entries(ws.providers)) {
    if (!entry) continue;
    const id = rawId as WebSearchProviderId;
    if (entry.baseUrl?.trim() === "") delete entry.baseUrl;
    if (entry.apiKey === "") delete entry.apiKey;
    if (entry.apiKeyEnv?.trim() === "") delete entry.apiKeyEnv;
    if (entry.proxy?.trim() === "") delete entry.proxy;
    if (entry.engineId?.trim() === "") delete entry.engineId;
    if (entry.model?.trim() === "") delete entry.model;
    if (entry.mode?.trim() === "") delete entry.mode;
    if (entry.category?.trim() === "") delete entry.category;
    if (entry.engine?.trim() === "") delete entry.engine;
    if (entry.queryParam?.trim() === "") delete entry.queryParam;
    const keys = Object.keys(entry.headers ?? {});
    if (
      keys.length === 0 &&
      !entry.baseUrl &&
      !entry.apiKey &&
      !entry.apiKeyEnv &&
      !entry.proxy &&
      entry.timeoutMs === undefined &&
      entry.maxResults === undefined &&
      !entry.depth &&
      !entry.safeSearch &&
      entry.includeAnswer === undefined &&
      entry.includeContent === undefined &&
      !entry.engineId &&
      !entry.model &&
      !entry.mode &&
      !entry.topic &&
      !entry.category &&
      !entry.engine &&
      !entry.method &&
      !entry.queryParam
    ) {
      delete ws.providers[id];
    }
  }
}

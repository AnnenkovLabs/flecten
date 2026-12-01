import {
  WEB_SEARCH_PROVIDERS,
  type WebSearchConfig,
  type WebSearchProviderConfig,
  type WebSearchProviderId,
  type WebSearchProviderInfo,
  webSearchProviderMeta,
  webSearchSecretKey,
} from "../../shared/web-search";
import { trimTrailingSlashes } from "../util/text";

export function sameWebSearchDestination(
  id: WebSearchProviderId,
  input: WebSearchProviderConfig,
  previous: WebSearchProviderConfig,
): boolean {
  const fallback = webSearchProviderMeta(id).defaultBaseUrl;
  const leftUrl = trimTrailingSlashes((input.baseUrl ?? fallback).trim());
  const rightUrl = trimTrailingSlashes((previous.baseUrl ?? fallback).trim());
  return leftUrl === rightUrl && (input.proxy ?? "") === (previous.proxy ?? "");
}

export function sanitizeWebSearch(
  webSearch: WebSearchConfig | undefined,
  maskValues: (values: Record<string, string> | undefined) => void,
): void {
  if (!webSearch) return;
  for (const entry of Object.values(webSearch.providers)) {
    if (!entry) continue;
    delete entry.apiKey;
    maskValues(entry.headers);
  }
}

export function mergeWebSearchSecrets(
  input: WebSearchConfig | undefined,
  current: WebSearchConfig | undefined,
  clear: string[],
  mask: string,
  mergeValues: (
    label: string,
    input: Record<string, string> | undefined,
    previous: Record<string, string> | undefined,
  ) => Record<string, string>,
  rejectMasked: (label: string, input: Record<string, string> | undefined) => void,
): WebSearchConfig | undefined {
  if (!input) return undefined;
  const providers: WebSearchConfig["providers"] = {};
  for (const [rawId, entry] of Object.entries(input.providers)) {
    if (!entry) continue;
    const id = rawId as WebSearchProviderId;
    const previous = current?.providers[id];
    const allowMask = previous ? sameWebSearchDestination(id, entry, previous) : false;
    const clearKey = clear.includes(webSearchSecretKey(id));
    let apiKey = clearKey ? undefined : entry.apiKey;
    if (apiKey === mask) {
      if (!allowMask || !previous?.apiKey) {
        throw new Error(
          `web search provider "${id}": cannot keep a masked apiKey after changing baseUrl or proxy`,
        );
      }
      apiKey = previous.apiKey;
    }
    if (!clearKey && apiKey === undefined && allowMask) apiKey = previous?.apiKey;
    if (!allowMask) rejectMasked(`web search provider "${id}" headers`, entry.headers);
    const next: WebSearchProviderConfig = {
      ...entry,
      headers: allowMask
        ? mergeValues(`web search provider "${id}" headers`, entry.headers, previous?.headers)
        : entry.headers,
    };
    delete next.apiKey;
    if (apiKey) next.apiKey = apiKey;
    providers[id] = next;
  }
  return { ...input, providers };
}

export function collectWebSearchSecrets(
  webSearch: WebSearchConfig | undefined,
  values: Set<string>,
  addSecretHeaders: (values: Set<string>, headers: Record<string, string> | undefined) => void,
): void {
  for (const meta of WEB_SEARCH_PROVIDERS) {
    const entry = webSearch?.providers[meta.id];
    if (entry?.apiKey) values.add(entry.apiKey);
    if (entry?.headers) addSecretHeaders(values, entry.headers);
    const envNames = [
      entry?.apiKeyEnv?.trim(),
      meta.defaultApiKeyEnv,
      ...(meta.extraEnvKeys ?? []),
    ].filter((name): name is string => Boolean(name));
    for (const name of envNames) {
      const value = process.env[name]?.trim();
      if (value) values.add(value);
    }
  }
}

export function webSearchProviderViews(webSearch: WebSearchConfig | undefined): {
  provider: WebSearchProviderId;
  providers: WebSearchProviderInfo[];
} {
  const activeId: WebSearchProviderId = webSearch?.provider ?? "duckduckgo";
  const providers: WebSearchProviderInfo[] = WEB_SEARCH_PROVIDERS.map((meta) => {
    const entry = webSearch?.providers[meta.id];
    const candidates = [
      entry?.apiKeyEnv?.trim(),
      meta.defaultApiKeyEnv,
      ...(meta.extraEnvKeys ?? []),
    ].filter((name): name is string => Boolean(name));
    const envConfigured = candidates.find((name) => Boolean(process.env[name]?.trim()));
    const keySource: WebSearchProviderInfo["keySource"] = envConfigured
      ? "env"
      : entry?.apiKey
        ? "stored"
        : "none";
    const apiKeySet = keySource !== "none";
    const effectiveBaseUrl = (entry?.baseUrl ?? meta.defaultBaseUrl).trim();
    const hasBaseUrl = !meta.requiresBaseUrl || effectiveBaseUrl.length > 0;
    const hasEngineId =
      !meta.requiresEngineId ||
      Boolean(entry?.engineId?.trim() || process.env.GOOGLE_SEARCH_CX?.trim());
    const hasAuth = meta.authMode !== "required" || apiKeySet;
    return {
      id: meta.id,
      name: meta.name,
      category: meta.category,
      apiKeySet,
      keySource,
      ...(envConfigured ? { envConfigured } : {}),
      headersCount: Object.keys(entry?.headers ?? {}).length,
      configured: hasAuth && hasBaseUrl && hasEngineId,
      active: meta.id === activeId,
    };
  });
  return { provider: activeId, providers };
}

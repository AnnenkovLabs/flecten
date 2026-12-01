import {
  WEB_SEARCH_PROVIDER_IDS,
  WebSearchConfigSchema,
  type WebSearchProviderId,
  WebSearchProviderIdSchema,
  type WebSearchTestResult,
} from "../../shared/web-search";
import type { HarnessConfig } from "../config/schema";
import { testWebSearchProvider } from "../tools/web/search-providers";
import { isObject } from "../util/json";
import { configSecrets, mergeSecrets } from "./provider-secrets";
import { sandboxFor } from "./service-policy";

export async function runWebSearchTest(
  input: {
    providerId: WebSearchProviderId;
    query?: string;
    config?: unknown;
  },
  current: HarnessConfig,
  cwd: string,
): Promise<WebSearchTestResult> {
  const providerId = WebSearchProviderIdSchema.parse(input.providerId);
  const query = input.query?.trim() || "flecten AI coding agent";
  let effectiveConfig = current;
  if (isObject(input.config)) {
    const candidate = { ...current, webSearch: input.config };
    const parsed = WebSearchConfigSchema.parse(candidate.webSearch);
    const merged = mergeSecrets({ ...current, webSearch: parsed }, current, []);
    effectiveConfig = merged;
  }
  const webSearch = effectiveConfig.webSearch ?? WebSearchConfigSchema.parse({});
  const controller = new AbortController();
  return testWebSearchProvider(providerId, webSearch, query, {
    sessionId: "settings-test",
    cwd,
    signal: controller.signal,
    logDir: cwd,
    limits: effectiveConfig.tools,
    reads: {
      record() {},
      isUnchanged: () => false,
    } as never,
    sandbox: sandboxFor(effectiveConfig, cwd),
    secrets: configSecrets(effectiveConfig),
  });
}

export function parseWebSearchTestCommand(command: Record<string, unknown>): {
  providerId: WebSearchProviderId;
  query?: string;
  config?: unknown;
} {
  const providerId = WebSearchProviderIdSchema.parse(command.providerId);
  if (!WEB_SEARCH_PROVIDER_IDS.includes(providerId)) {
    throw new Error(`Unknown web search provider: ${String(command.providerId)}`);
  }
  const query = typeof command.query === "string" ? command.query : undefined;
  return {
    providerId,
    ...(query !== undefined ? { query } : {}),
    ...(command.config !== undefined ? { config: command.config } : {}),
  };
}

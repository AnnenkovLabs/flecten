import type { AgentInfo } from "../agent-types";
import type { ModelInfo, ProviderProtocol, ProviderSettings } from "../types";

export interface ProbeResult {
  text: boolean;
  tools: boolean;
  reasoning?: boolean;
  latencyMs: number;
  error?: string;
}

export interface ProviderActualizeResult {
  providerId: string;
  modelMetadataBaseline?: Record<string, ModelInfo>;
  info: AgentInfo;
  models: number;
  added: string[];
  updated: string[];
  removed: string[];
  warnings: string[];
  probedModel: string;
  probe: ProbeResult;
}

export interface ModelMetadataResult {
  model: ModelInfo;
  warnings: string[];
}

export interface CatalogSummary {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKeyEnv?: string;
  modelCount: number;
}

export interface ProviderInfo {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKeyEnv?: string;
  signIn?: "chatgpt";
  apiKeySet: boolean;
  keySource?: "command" | "stored" | "env" | "none";
  models: Record<string, ModelInfo>;
  active: boolean;
}

export interface CatalogProviderInfo {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  protocolBaseUrls?: Partial<Record<ProviderProtocol, string>>;
  apiKeyEnv?: string;
  models: Record<string, ModelInfo>;
  source: string;
}

export interface DiscoverResult {
  providerId: string;
  providerName: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  protocolBaseUrls?: Partial<Record<ProviderProtocol, string>>;
  detectedProtocols?: ProviderProtocol[];
  models: Record<string, ModelInfo>;
  warnings: string[];
}

export interface ProviderTestResult {
  ok: boolean;
  message: string;
  latencyMs: number;
  errorKind?: string;
  status?: number;
}

export interface CatalogStatus {
  updatedAt?: string;
  stale: boolean;
  providers: number;
  models: number;
  fallbackModels: number;
}

export type ProviderCommand =
  | { type: "chatgpt.status"; requestId: string; refresh?: boolean }
  | { type: "chatgpt.login" | "chatgpt.login.cancel"; requestId: string }
  | { type: "chatgpt.remove"; requestId: string; id: string }
  | {
      type: "chatgpt.priority";
      requestId: string;
      id: string;
      priority: import("../../../../shared/chatgpt").ChatGptPriority;
    }
  | { type: "provider.inspect"; requestId: string; baseUrl: string }
  | { type: "catalog.list"; requestId: string }
  | { type: "catalog.provider"; requestId: string; id: string }
  | { type: "catalog.status"; requestId: string }
  | { type: "catalog.sync"; requestId: string }
  | { type: "provider.actualize"; requestId: string; id: string }
  | { type: "provider.reauthorize"; requestId: string; id: string; model: string }
  | { type: "model.probe"; requestId: string; provider: string; model: string }
  | {
      type: "provider.discover";
      requestId: string;
      protocol?: ProviderProtocol | "auto";
      baseUrl: string;
      apiKey?: string;
      headers?: Record<string, string>;
    }
  | {
      type: "provider.test";
      requestId: string;
      model: string;
      providerId?: string;
      draftToken?: string;
    }
  | {
      type: "model.metadata";
      requestId: string;
      model: string;
      providerId?: string;
      draftToken?: string;
      refresh?: boolean;
    }
  | { type: "provider.draft"; requestId: string; provider: ProviderSettings; providerId?: string }
  | {
      type: "images.models";
      requestId: string;
      service: string;
      images?: import("../../../../shared/image-generation").ImagesConfig;
    }
  | {
      type: "websearch.test";
      requestId: string;
      providerId: import("../../../../shared/web-search").WebSearchProviderId;
      query?: string;
      config?: import("../../../../shared/web-search").WebSearchConfig;
    }
  | {
      type: "model.set";
      requestId: string;
      provider: string;
      model: string;
      sessionId?: string;
      reasoning?: import("../types").ReasoningEffort;
      variant?: string;
    };

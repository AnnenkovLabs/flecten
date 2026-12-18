import type { Protocol } from "../config/schema";
import { trimTrailingSlashes } from "../util/text";

const DEFAULT_BASE_URLS: Record<string, string> = {
  openai: "https://api.openai.com/v1",
  anthropic: "https://api.anthropic.com",
  google: "https://generativelanguage.googleapis.com/v1beta",
  openrouter: "https://openrouter.ai/api/v1",
  deepseek: "https://api.deepseek.com",
  moonshotai: "https://api.moonshot.ai/v1",
  zai: "https://api.z.ai/api/paas/v4",
  alibaba: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
  groq: "https://api.groq.com/openai/v1",
  cerebras: "https://api.cerebras.ai/v1",
};

export function protocolFor(
  id: string,
  npm: string | undefined,
  api: string | undefined,
): Protocol {
  const text = `${id} ${npm ?? ""} ${api ?? ""}`.toLowerCase();
  if (id === "google" || text.includes("@ai-sdk/google") || text.includes("generativelanguage")) {
    return "gemini";
  }
  if (text.includes("@ai-sdk/anthropic") || text.includes("anthropic.com")) {
    return "anthropic-messages";
  }
  if (id === "openai" || (text.includes("@ai-sdk/openai") && !text.includes("compatible"))) {
    return "openai-responses";
  }
  return "openai-chat";
}

export function baseUrlFor(id: string, api: string | undefined): string | undefined {
  if (api) {
    if (api.includes("$") || api.includes("<")) return undefined;
    return trimTrailingSlashes(api);
  }
  return DEFAULT_BASE_URLS[id];
}

export function supportedSdk(npm: string | undefined): boolean {
  if (!npm) return true;
  const value = npm.toLowerCase();
  if (value.includes("cohere") || value.includes("bedrock") || value.includes("vertex")) {
    return false;
  }
  return true;
}

// Catalog metadata cannot expand the set of origins authorized to receive a key.
export function sameOrigin(base: string, candidate: string): boolean {
  const target = URL.parse(candidate);
  const source = URL.parse(base);
  return (
    !!target &&
    !!source &&
    target.origin !== "null" &&
    target.origin === source.origin &&
    !target.username &&
    !target.password
  );
}

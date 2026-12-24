import type { HarnessConfig } from "../../config/schema";
import { resolveApiKey } from "../../providers/registry";
import { createProviderFetch } from "../../providers/transport";

export function voiceApi(
  config: HarnessConfig,
  providerId: string,
  operation: "transcriptions" | "speech",
) {
  const provider = config.providers[providerId];
  // A ChatGPT sign-in has dictation of its own and no speech synthesis.
  if (
    !provider ||
    !["openai-chat", "openai-responses"].includes(provider.protocol) ||
    (provider.signIn && operation === "speech")
  ) {
    throw new Error(
      operation === "transcriptions"
        ? "Select a speech recognition provider in Settings -> General -> Voice input."
        : "Select an OpenAI-compatible speech synthesis provider.",
    );
  }
  const url = new URL(provider.baseUrl);
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password)
    throw new Error("Use an HTTP or HTTPS URL without embedded credentials.");
  if (!url.pathname.endsWith("/")) url.pathname += "/";
  url.pathname += `audio/${operation}`;
  return {
    label: provider.name ?? providerId,
    signIn: provider.signIn,
    post(body: FormData | string, signal: AbortSignal) {
      const key = resolveApiKey(providerId, provider);
      const headers = new Headers(provider.headers);
      if (typeof body === "string") headers.set("Content-Type", "application/json");
      else headers.delete("Content-Type");
      if (key) headers.set("Authorization", `Bearer ${key}`);
      const transport = createProviderFetch({
        headers: Object.fromEntries(headers),
        ...(provider.proxy ? { proxy: provider.proxy } : {}),
        timeoutMs: 60_000,
      });
      return transport(url, { method: "POST", body, redirect: "error", signal });
    },
  };
}

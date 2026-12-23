import { z } from "zod";
import type { ModelConfig } from "../../config/schema";
import { isReasoningEffort } from "../../core/types";
import { HarnessError } from "../../errors";
import { chatGptPool } from "./pool";

// ponytail: ChatGPT hides models that need a newer client; raise this with Codex releases.
const CODEX_CLIENT_VERSION = "0.177.4";
const TIMEOUT_MS = 15_000;

const Catalog = z.object({ models: z.array(z.unknown()) });
const Entry = z.object({
  slug: z.string().min(1),
  display_name: z.string().min(1).optional(),
  context_window: z.number().int().positive().nullish(),
  supported_reasoning_levels: z.array(z.object({ effort: z.string() })).default([]),
  input_modalities: z.array(z.string()).default(["text"]),
  visibility: z.string(),
  priority: z.number(),
  supports_reasoning_effort_updates: z.boolean().nullish(),
});

function modelConfig(entry: z.infer<typeof Entry>): ModelConfig {
  return {
    name: entry.display_name ?? entry.slug,
    ...(entry.context_window ? { context: entry.context_window } : {}),
    tools: true,
    reasoning: true,
    reasoningMode: "effort",
    reasoningLevels: entry.supported_reasoning_levels
      .map((level) => level.effort)
      .filter(isReasoningEffort),
    vision: entry.input_modalities.includes("image"),
    modalities: { input: entry.input_modalities },
    temperature: false,
    promptCache: true,
    compat: { effortUpdates: entry.supports_reasoning_effort_updates === true },
  };
}

/** The models the signed-in plan offers, in the order ChatGPT lists them. */
export async function fetchChatGptModels(
  signal: AbortSignal,
  account?: string,
): Promise<Record<string, ModelConfig>> {
  const response = await chatGptPool.request(
    `codex/models?client_version=${CODEX_CLIENT_VERSION}`,
    {},
    AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]),
    account,
  );
  if (!response.ok) {
    throw new HarnessError(
      "provider_failed",
      `ChatGPT refused the model list (${response.status}).`,
    );
  }
  const listed = Catalog.parse(await response.json())
    .models.flatMap((value) => Entry.safeParse(value).data ?? [])
    .filter((entry) => entry.visibility === "list")
    .sort((left, right) => left.priority - right.priority);
  if (listed.length === 0) {
    throw new HarnessError("provider_failed", "ChatGPT returned no models.");
  }
  return Object.fromEntries(listed.map((entry) => [entry.slug, modelConfig(entry)]));
}

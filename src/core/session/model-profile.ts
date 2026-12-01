export type ModelFamily = "openai-codex" | "anthropic" | "glm-kimi" | "open-weight" | "generic";

export type EditFormat = "apply_patch" | "edit" | "hashline";

export interface HarnessProfile {
  family: ModelFamily;
  editFormat: EditFormat;
  keepWriteWithPatch: boolean;
  reasoningSandwich: boolean;
}

export interface ModelProfileOverrides {
  editFormat?: EditFormat | undefined;
  reasoningSandwich?: boolean | undefined;
}

const GLM_KIMI_TOKENS = ["glm", "kimi", "moonshot", "z.ai", "zai", "zhipu"] as const;
const OPEN_WEIGHT_MODEL_TOKENS = [
  "deepseek",
  "qwen",
  "grok",
  "minimax",
  "llama",
  "mistral",
  "local",
  "ollama",
  "lmstudio",
] as const;
const OPEN_WEIGHT_PROVIDER_TOKENS = ["local", "ollama", "lmstudio", "deepseek", "xai"] as const;

function hasAnyToken(haystack: string, tokens: readonly string[]): boolean {
  for (const token of tokens) {
    if (haystack.includes(token)) return true;
  }
  return false;
}

function baseProfile(modelId?: string, providerId?: string): HarnessProfile {
  const id = (modelId ?? "").toLowerCase();
  const provider = (providerId ?? "").toLowerCase();

  if (
    !id.includes("oss") &&
    !id.includes("gpt-4") &&
    (id.includes("gpt-5") || id.includes("gpt-6") || id.includes("codex"))
  ) {
    return {
      family: "openai-codex",
      editFormat: "apply_patch",
      keepWriteWithPatch: true,
      reasoningSandwich: true,
    };
  }

  if (id.includes("claude") || provider.includes("anthropic")) {
    return {
      family: "anthropic",
      editFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  if (hasAnyToken(id, GLM_KIMI_TOKENS) || hasAnyToken(provider, GLM_KIMI_TOKENS)) {
    return {
      family: "glm-kimi",
      editFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  if (
    hasAnyToken(id, OPEN_WEIGHT_MODEL_TOKENS) ||
    hasAnyToken(provider, OPEN_WEIGHT_PROVIDER_TOKENS)
  ) {
    return {
      family: "open-weight",
      editFormat: "hashline",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  return {
    family: "generic",
    editFormat: "edit",
    keepWriteWithPatch: false,
    reasoningSandwich: false,
  };
}

export function compileModelProfile(
  modelId?: string,
  providerId?: string,
  overrides?: ModelProfileOverrides,
): HarnessProfile {
  const profile = baseProfile(modelId, providerId);
  if (!overrides) return profile;
  return {
    ...profile,
    ...(overrides.editFormat !== undefined ? { editFormat: overrides.editFormat } : {}),
    ...(overrides.reasoningSandwich !== undefined
      ? { reasoningSandwich: overrides.reasoningSandwich }
      : {}),
  };
}

/** Backward-compatible check used by available-tools.ts callers. */
export function usesPatchModel(modelId?: string): boolean {
  return compileModelProfile(modelId).editFormat === "apply_patch";
}

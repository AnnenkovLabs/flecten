import { loadCalibratedProfile } from "./calibrated-profiles";

export type ModelFamily =
  | "openai-codex"
  | "anthropic"
  | "gemini"
  | "deepseek"
  | "glm-kimi"
  | "open-weight"
  | "generic";

export type HarnessArchetype = "frontier-minimal" | "structured-open" | "guided-small";

export type EditFormat = "apply_patch" | "edit" | "hashline";

export interface HarnessProfile {
  family: ModelFamily;
  archetype: HarnessArchetype;
  editFormat: EditFormat;
  /** Python edits perform markedly better with exact replace than hashline across open models. */
  pythonEditFormat: EditFormat;
  keepWriteWithPatch: boolean;
  reasoningSandwich: boolean;
}

export interface ModelProfileOverrides {
  archetype?: HarnessArchetype | undefined;
  editFormat?: EditFormat | undefined;
  pythonEditFormat?: EditFormat | undefined;
  reasoningSandwich?: boolean | undefined;
}

const GLM_KIMI_TOKENS = ["glm", "kimi", "moonshot", "z.ai", "zai", "zhipu"] as const;
const DEEPSEEK_TOKENS = ["deepseek"] as const;
const GEMINI_TOKENS = ["gemini"] as const;
const OPEN_WEIGHT_MODEL_TOKENS = [
  "qwen",
  "grok",
  "minimax",
  "llama",
  "mistral",
  "local",
  "ollama",
  "lmstudio",
] as const;
const OPEN_WEIGHT_PROVIDER_TOKENS = ["local", "ollama", "lmstudio", "xai"] as const;
const SMALL_MODEL_TOKENS = [
  "30b",
  "32b",
  "24b",
  "14b",
  "8b",
  "7b",
  "3b",
  "haiku",
  "mini",
  "nano",
  "lite",
  "local",
  "ollama",
  "lmstudio",
] as const;
const FRONTIER_ANTHROPIC_TOKENS = [
  "opus-5",
  "opus 5",
  "sonnet-5",
  "sonnet 5",
  "fable-5",
  "fable 5",
  "claude-5",
  "opus-4-6",
  "opus-4.6",
  "opus-4-7",
  "opus-4.7",
] as const;
const VALID_ARCHETYPES = new Set<string>(["frontier-minimal", "structured-open", "guided-small"]);

function hasAnyToken(haystack: string, tokens: readonly string[]): boolean {
  for (const token of tokens) {
    if (haystack.includes(token)) return true;
  }
  return false;
}

function isSmallModel(id: string, provider: string): boolean {
  if (id.includes("minimax")) return false;
  return (
    hasAnyToken(id, SMALL_MODEL_TOKENS) ||
    provider.includes("ollama") ||
    provider.includes("lmstudio")
  );
}

function envArchetypeOverride(): HarnessArchetype | undefined {
  const raw = process.env.FLECTEN_ARCHETYPE?.trim().toLowerCase();
  if (raw && VALID_ARCHETYPES.has(raw)) return raw as HarnessArchetype;
  return undefined;
}

function baseProfile(modelId?: string, providerId?: string): HarnessProfile {
  const id = (modelId ?? "").toLowerCase();
  const provider = (providerId ?? "").toLowerCase();

  if (
    !id.includes("oss") &&
    !id.includes("gpt-4") &&
    (id.includes("gpt-5") || id.includes("gpt-6") || id.includes("codex"))
  ) {
    const small = id.includes("mini") || id.includes("nano");
    return {
      family: "openai-codex",
      archetype: small ? "guided-small" : "frontier-minimal",
      editFormat: "apply_patch",
      pythonEditFormat: "apply_patch",
      keepWriteWithPatch: true,
      reasoningSandwich: false,
    };
  }

  if (id.includes("claude") || provider.includes("anthropic")) {
    const archetype: HarnessArchetype = id.includes("haiku")
      ? "guided-small"
      : hasAnyToken(id, FRONTIER_ANTHROPIC_TOKENS)
        ? "frontier-minimal"
        : "structured-open";
    return {
      family: "anthropic",
      archetype,
      editFormat: "edit",
      pythonEditFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  if (
    hasAnyToken(id, GEMINI_TOKENS) ||
    provider.includes("gemini") ||
    provider.includes("google")
  ) {
    const frontier = id.includes("gemini-4") && !id.includes("flash") && !id.includes("lite");
    return {
      family: "gemini",
      archetype: frontier ? "frontier-minimal" : "structured-open",
      editFormat: "edit",
      pythonEditFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  // Empirical 2026 edit benchmarks show DeepSeek loses accuracy and adds tokens with hashline.
  if (hasAnyToken(id, DEEPSEEK_TOKENS) || hasAnyToken(provider, DEEPSEEK_TOKENS)) {
    return {
      family: "deepseek",
      archetype: isSmallModel(id, provider) ? "guided-small" : "structured-open",
      editFormat: "edit",
      pythonEditFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  // GLM and Kimi gain markedly from hashline on JS/TS/Rust while preferring standard edit on Python.
  if (hasAnyToken(id, GLM_KIMI_TOKENS) || hasAnyToken(provider, GLM_KIMI_TOKENS)) {
    return {
      family: "glm-kimi",
      archetype: isSmallModel(id, provider) ? "guided-small" : "structured-open",
      editFormat: "hashline",
      pythonEditFormat: "edit",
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
      archetype: isSmallModel(id, provider) ? "guided-small" : "structured-open",
      editFormat: "hashline",
      pythonEditFormat: "edit",
      keepWriteWithPatch: false,
      reasoningSandwich: false,
    };
  }

  return {
    family: "generic",
    archetype: isSmallModel(id, provider) ? "guided-small" : "structured-open",
    editFormat: "edit",
    pythonEditFormat: "edit",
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
  const calibrated = loadCalibratedProfile(modelId, providerId);
  const envArchetype = envArchetypeOverride();
  return {
    ...profile,
    ...(calibrated
      ? {
          archetype: calibrated.archetype,
          editFormat: calibrated.editFormat,
          pythonEditFormat: calibrated.pythonEditFormat,
        }
      : {}),
    ...(envArchetype ? { archetype: envArchetype } : {}),
    ...(overrides?.archetype !== undefined ? { archetype: overrides.archetype } : {}),
    ...(overrides?.editFormat !== undefined ? { editFormat: overrides.editFormat } : {}),
    ...(overrides?.pythonEditFormat !== undefined
      ? { pythonEditFormat: overrides.pythonEditFormat }
      : {}),
    ...(overrides?.reasoningSandwich !== undefined
      ? { reasoningSandwich: overrides.reasoningSandwich }
      : {}),
  };
}

/** A window this small cannot hold the `common` and `large` tool schemas next to the task. */
export const SMALL_CONTEXT_WINDOW = 100_000;

export function isFrontierModel(modelId?: string, providerId?: string): boolean {
  return compileModelProfile(modelId, providerId).archetype === "frontier-minimal";
}

/** How much waits behind `tool_search`: each level includes the ones before it. */
export function toolsWaitUpTo(
  modelId: string | undefined,
  providerId: string | undefined,
  contextWindow: number | undefined,
): "rare" | "common" | "large" {
  if (contextWindow !== undefined && contextWindow <= SMALL_CONTEXT_WINDOW) return "large";
  return isFrontierModel(modelId, providerId) ? "common" : "rare";
}

/** Backward-compatible check used by available-tools.ts callers. */
export function usesPatchModel(modelId?: string): boolean {
  return compileModelProfile(modelId).editFormat === "apply_patch";
}

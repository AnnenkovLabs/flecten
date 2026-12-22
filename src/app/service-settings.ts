import { mergeModelDraft } from "../../shared/model-draft";
import { type HarnessConfig, HarnessConfigSchema } from "../config/schema";
import { listShellProfiles } from "../terminal/profiles";
import { configWithAccessMode } from "./access";
import { mergeSecrets } from "./provider-secrets";
import { sanitizeConfig } from "./service-policy";
import type { AppInfo, AppService, ModelChoiceInput, SettingsPayload } from "./service-types";
import { validateModelChoice, withModelChoice } from "./session-models";

const SKIP_SECTION_MERGE = new Set(["providers", "useDefaults", "schemaVersion"]);

function sameValue(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (typeof left !== typeof right || left === null || right === null) return false;
  if (Array.isArray(left) || Array.isArray(right)) {
    if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) return false;
    return left.every((item, index) => sameValue(item, right[index]));
  }
  if (typeof left === "object") {
    const a = left as Record<string, unknown>;
    const b = right as Record<string, unknown>;
    const aKeys = Object.keys(a).filter((key) => a[key] !== undefined);
    const bKeys = Object.keys(b).filter((key) => b[key] !== undefined);
    if (aKeys.length !== bKeys.length) return false;
    return aKeys.every((key) => sameValue(a[key], b[key]));
  }
  return false;
}

function mergeTopLevelSections(
  next: HarnessConfig,
  parsed: HarnessConfig,
  live: HarnessConfig,
  baseline: HarnessConfig,
  clear: readonly string[],
): void {
  const clearWebSearch = clear.some((key) => key.startsWith("webSearch."));
  const clearImages = clear.some((key) => key.startsWith("images:"));
  const keys = new Set([...Object.keys(live), ...Object.keys(parsed), ...Object.keys(baseline)]);
  const target = next as Record<string, unknown>;
  const draft = parsed as Record<string, unknown>;
  const currentLive = live as Record<string, unknown>;
  const original = baseline as Record<string, unknown>;
  for (const key of keys) {
    if (SKIP_SECTION_MERGE.has(key)) continue;
    if (key === "webSearch" && clearWebSearch) continue;
    if (key === "images" && clearImages) continue;
    if (!sameValue(draft[key], original[key])) continue;
    if (currentLive[key] === undefined) delete target[key];
    else target[key] = structuredClone(currentLive[key]);
  }
  if (!next.providers[next.provider]) {
    next.provider = parsed.provider;
    next.model = parsed.model;
    if (parsed.reasoning === undefined) delete next.reasoning;
    else next.reasoning = parsed.reasoning;
    if (parsed.variant === undefined) delete next.variant;
    else next.variant = parsed.variant;
  }
}

/** Global settings mutations share the service's serialized commit and live config. */
export function settingsActions(
  current: () => HarnessConfig,
  commit: (
    next: HarnessConfig | (() => HarnessConfig),
    clearSecrets?: string[],
  ) => Promise<unknown>,
  info: () => AppInfo,
  selectSession?: (input: ModelChoiceInput & { sessionId: string }) => Promise<AppInfo>,
  subagentRoles?: () => SettingsPayload["subagentRoles"],
): Pick<
  AppService,
  "settings" | "setAccessMode" | "saveSettings" | "setModel" | "exportProviders"
> {
  return {
    settings: () => ({
      config: sanitizeConfig(current()),
      info: info(),
      subagentRoles: subagentRoles?.() ?? [],
      terminalProfiles: listShellProfiles(),
    }),
    exportProviders: (names) =>
      Object.fromEntries(
        names.map((name) => {
          const provider = current().providers[name];
          if (!provider?.apiKey || provider.auth)
            throw new Error(`${name} has no API key to copy. Sign-ins cannot be copied.`);
          return [name, structuredClone(provider)];
        }),
      ),
    setAccessMode: (mode) => commit(() => configWithAccessMode(current(), mode)).then(info),
    async saveSettings(input) {
      const parsed = HarnessConfigSchema.parse(input.config);
      const baseline =
        input.baseline === undefined ? undefined : HarnessConfigSchema.parse(input.baseline);
      const clear = input.clearApiKeys ?? [];
      await commit(() => {
        const live = current();
        const next = { ...mergeSecrets(parsed, live, clear), useDefaults: false };
        if (baseline !== undefined) {
          mergeTopLevelSections(next, parsed, live, baseline, clear);
        }
        for (const [id, provider] of Object.entries(next.providers)) {
          const saved = live.providers[id];
          const original = baseline?.providers[id];
          if (!saved || !original) continue;
          if (provider.protocol !== original.protocol || provider.baseUrl !== original.baseUrl)
            continue;
          provider.models = mergeModelDraft(saved.models, provider.models, original.models);
          provider.modelMetadataBaseline = mergeModelDraft(
            saved.modelMetadataBaseline ?? {},
            provider.modelMetadataBaseline ?? {},
            original.modelMetadataBaseline ?? {},
          );
        }
        return HarnessConfigSchema.parse(next);
      }, clear);
      return info();
    },
    async setModel(input) {
      const config = current();
      validateModelChoice(config, input);
      if (input.sessionId !== undefined) {
        if (!selectSession) throw new Error("Session model selection is unavailable");
        return selectSession({ ...input, sessionId: input.sessionId });
      }
      await commit(() => withModelChoice(current(), input));
      return info();
    },
  };
}

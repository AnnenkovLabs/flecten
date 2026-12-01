import type { HarnessConfig, ModelConfig } from "../config/schema";

/** Picks the first enabled model from a provider catalog, falling back to any available entry. */
export function pickFallbackModel(models: Record<string, ModelConfig>): string | undefined {
  const entries = Object.entries(models);
  return entries.find(([, model]) => !model.disabled)?.[0] ?? entries[0]?.[0];
}

/**
 * Repairs active, role, vision, small-task, translation, and failover references after models
 * are removed from a provider catalog so saved config never points at missing models.
 */
export function reconcileProviderModels(config: HarnessConfig, providerId: string): string[] {
  const provider = config.providers[providerId];
  if (!provider) return [];
  const models = provider.models;
  const warnings: string[] = [];

  if (config.provider === providerId) {
    if (!models[config.model]) {
      const previous = config.model;
      const fallback = pickFallbackModel(models);
      if (fallback) {
        config.model = fallback;
        delete config.variant;
        warnings.push(
          `Active model "${previous}" is no longer returned by the provider and was removed. Switched to "${fallback}".`,
        );
      }
    } else if (config.variant && !models[config.model]?.variants?.[config.variant]) {
      delete config.variant;
    }
  }

  for (const role of ["talker", "worker"] as const) {
    const choice = config.conversation?.[role];
    if (!choice || choice.provider !== providerId) continue;
    if (!models[choice.model]) {
      delete config.conversation?.[role];
      warnings.push(
        `${role === "talker" ? "Talker" : "Worker"} model "${choice.model}" is no longer returned by the provider and was cleared.`,
      );
    } else if (choice.variant && !models[choice.model]?.variants?.[choice.variant]) {
      delete choice.variant;
    }
  }

  const subagentModels = config.subagents?.models;
  if (subagentModels) {
    for (const [roleId, choice] of Object.entries(subagentModels)) {
      if (choice.provider !== providerId) continue;
      if (!models[choice.model]) {
        delete subagentModels[roleId];
        warnings.push(
          `Subagent "${roleId}" model "${choice.model}" is no longer returned by the provider and was cleared.`,
        );
      } else if (choice.variant && !models[choice.model]?.variants?.[choice.variant]) {
        delete choice.variant;
      }
    }
  }

  if (config.twin?.model && config.twin.model.provider === providerId) {
    const choice = config.twin.model;
    if (!models[choice.model]) {
      delete config.twin.model;
      warnings.push(
        `Twin model "${choice.model}" is no longer returned by the provider and was cleared.`,
      );
    } else if (choice.variant && !models[choice.model]?.variants?.[choice.variant]) {
      delete choice.variant;
    }
  }

  if (config.vision?.model && (config.vision.provider || config.provider) === providerId) {
    if (!models[config.vision.model]) {
      const previous = config.vision.model;
      config.vision.model = "";
      delete config.vision.variant;
      warnings.push(
        `Vision model "${previous}" is no longer returned by the provider and was cleared.`,
      );
    } else if (
      config.vision.variant &&
      !models[config.vision.model]?.variants?.[config.vision.variant]
    ) {
      delete config.vision.variant;
    }
  }

  if (config.smallTasks?.model && (config.smallTasks.provider || config.provider) === providerId) {
    if (!models[config.smallTasks.model]) {
      const previous = config.smallTasks.model;
      config.smallTasks.model = "";
      delete config.smallTasks.variant;
      warnings.push(
        `Small tasks model "${previous}" is no longer returned by the provider and was cleared.`,
      );
    } else if (
      config.smallTasks.variant &&
      !models[config.smallTasks.model]?.variants?.[config.smallTasks.variant]
    ) {
      delete config.smallTasks.variant;
    }
  }

  if (
    config.translation &&
    config.translation.provider === providerId &&
    config.translation.model &&
    !models[config.translation.model]
  ) {
    const previous = config.translation.model;
    config.translation.enabled = false;
    config.translation.model = "";
    warnings.push(
      `Translation model "${previous}" is no longer returned by the provider and was disabled.`,
    );
  }

  if (config.failover?.providers.length) {
    config.failover.providers = config.failover.providers.filter(
      (entry) => !(entry.provider === providerId && !models[entry.model]),
    );
    if (config.failover.enabled && config.failover.providers.length === 0) {
      config.failover.enabled = false;
    }
  }

  return warnings;
}

import { saveConfig } from "../config/load";
import { type HarnessConfig, PermissionsConfigSchema } from "../config/schema";
import type { PermissionRule } from "../security/types";
import { redactKnown } from "../util/redact";
import { configSecrets } from "./provider-secrets";
import { sameRule } from "./service-policy";

/** Keep the original config untouched until its atomic save succeeds. */
export function configWithRememberedRules(
  config: HarnessConfig,
  rules: readonly PermissionRule[],
): HarnessConfig | undefined {
  const next = structuredClone(config);
  const section = next.permissions ?? PermissionsConfigSchema.parse({});
  const additions = redactKnown([...rules], configSecrets(config)).filter(
    (rule) => !section.rules.some((known) => sameRule(known, rule)),
  );
  if (!additions.length) return undefined;
  section.rules = [...section.rules, ...additions];
  next.permissions = section;
  return next;
}

/** "Always allow" saves the rule in the project config, in turn with every other write. */
export function ruleMemory(
  cwd: string,
  serialized: (task: () => Promise<void>) => Promise<void>,
  project: { config(): HarnessConfig; replace(next: HarnessConfig): void },
) {
  return (rules: readonly PermissionRule[], signal: AbortSignal): Promise<void> =>
    serialized(async () => {
      signal.throwIfAborted();
      const next = configWithRememberedRules(project.config(), rules);
      if (!next) return;
      await saveConfig(cwd, next, { signal });
      project.replace(next);
    });
}

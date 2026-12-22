import { permissionPath } from "./permission-request-key";
import type {
  PermissionAction,
  PermissionDecision,
  PermissionPolicy,
  PermissionRequest,
  PermissionRule,
} from "./types";

export const POLICY_ORDER: Record<PermissionPolicy, number> = {
  deny: 3,
  ask: 2,
  allow: 1,
  auto: 0,
};

export type BaselinePermissionRule = PermissionRule & { readonly baseline?: true };

export function baselinePermissionRule(rule: PermissionRule): BaselinePermissionRule {
  return { ...rule, baseline: true };
}

export function isBaselineRule(rule: PermissionRule): boolean {
  return (rule as BaselinePermissionRule).baseline === true;
}

export function ruleSpecificity(rule: PermissionRule): number {
  return (rule.requestKey ? 8 : 0) + (rule.pathPrefix ? 2 : 0) + (rule.tool ? 1 : 0);
}

/**
 * Resolves matching action rules. Explicit user `deny` rules always override any `allow`;
 * category baseline defaults (from top-level permissions.*) apply only when no explicit rule
 * matches, allowing a default-deny category to be paired with explicit narrower pathPrefix rules.
 */
export function resolveActionRule(
  matches: readonly PermissionRule[],
  request: PermissionRequest,
  explain: (rule: PermissionRule, request: PermissionRequest) => string,
): PermissionDecision {
  const explicit = matches.filter((rule) => !isBaselineRule(rule));
  const baseline = matches.filter((rule) => isBaselineRule(rule));
  const explicitDenied = explicit.find((rule) => rule.policy === "deny");
  if (explicitDenied) return { policy: "deny", reason: explain(explicitDenied, request) };
  if (request.humanOnly) {
    return {
      policy: "ask",
      reason: "Provider protection requires human approval for this exact operation.",
      humanOnly: true,
    };
  }
  const checkpoint = matches.find((rule) => rule.policy === "ask" && rule.checkpoint);
  if (checkpoint) return { policy: "ask", reason: explain(checkpoint, request), humanOnly: true };

  const pool = [...(explicit.length > 0 ? explicit : baseline)];
  const baselineDenied = pool.find((rule) => rule.policy === "deny");
  if (baselineDenied) return { policy: "deny", reason: explain(baselineDenied, request) };
  pool.sort(
    (a, b) =>
      ruleSpecificity(b) - ruleSpecificity(a) ||
      (b.pathPrefix?.length ?? 0) - (a.pathPrefix?.length ?? 0) ||
      POLICY_ORDER[b.policy] - POLICY_ORDER[a.policy],
  );
  const rule = pool[0];
  if (!rule) {
    return {
      policy: "ask",
      reason: `${request.tool}: no matching rule; approval required.`,
    };
  }
  if (rule.policy === "auto" && request.safety !== "bounded") {
    return {
      policy: "ask",
      reason: `${request.tool}: unbounded operation requires independent review or user approval.`,
      review: true,
    };
  }
  return { policy: rule.policy, reason: explain(rule, request) };
}

/** True when no explicit broad deny blocks the tool and an explicit pathPrefix rule can permit it. */
export function hasScopedPermitRule(
  rules: readonly PermissionRule[],
  action: PermissionAction,
  tool: string,
  cwd: string,
): boolean {
  const normalizedCwd = permissionPath(cwd, cwd);
  const matchesScope = (rule: PermissionRule): boolean =>
    rule.risk === undefined &&
    rule.action === action &&
    (rule.tool === undefined || rule.tool === tool) &&
    (rule.cwd === undefined || permissionPath(rule.cwd, cwd) === normalizedCwd);

  const explicitBroadDeny = rules.some(
    (rule) =>
      !isBaselineRule(rule) &&
      rule.policy === "deny" &&
      rule.pathPrefix === undefined &&
      rule.requestKey === undefined &&
      matchesScope(rule),
  );
  if (explicitBroadDeny) return false;
  return rules.some(
    (rule) =>
      !isBaselineRule(rule) &&
      rule.policy !== "deny" &&
      rule.pathPrefix !== undefined &&
      matchesScope(rule),
  );
}

export function explainRule(rule: PermissionRule, request: PermissionRequest): string {
  const policy = {
    deny: "denied by rule",
    ask: "approval required",
    auto: "allowed automatically by rule",
    allow: "allowed by rule",
  }[rule.policy];
  return `${request.tool} (${request.action}): ${policy}.${rule.note ? ` Note: ${rule.note}.` : ""}`;
}

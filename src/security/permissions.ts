import { canonicalPath } from "../util/canonical-path";
import { newId } from "../util/ids";
import {
  explainRule,
  hasScopedPermitRule,
  isBaselineRule,
  POLICY_ORDER,
  resolveActionRule,
  ruleSpecificity,
} from "./permission-eval";
import {
  grantLabel,
  matchesPermissionRule,
  permissionPath,
  permissionPolicyKey,
  permissionRequestKey,
} from "./permission-request-key";
import { type SessionGrant, SessionGrantSchema, sessionGrantFor } from "./session-grant";
import type {
  ApprovalChoice,
  ApprovalDecision,
  LinesPolicy,
  PendingApproval,
  PermissionAction,
  PermissionDecision,
  PermissionEngineOptions,
  PermissionPolicy,
  PermissionRequest,
  PermissionRule,
} from "./types";

const ORDER = POLICY_ORDER;

export class PermissionEngine {
  private rules: PermissionRule[];
  private destructive: PermissionPolicy;
  private readonly pendingApprovals = new Map<string, PendingApproval>();
  private readonly decisions = new Map<string, ApprovalDecision>();
  private readonly sessionGrants = new Map<string, Set<string>>();
  private readonly directoryGrants = new Map<string, PermissionRule[]>();
  private readonly now: () => number;
  private readonly onRemember: PermissionEngineOptions["onRemember"];
  private readonly parent: PermissionEngine | undefined;
  private readonly saving = new Map<string, AbortController>();
  private readonly listeners = new Set<() => void>();
  private version = 0;
  private grantEpoch: string | undefined;
  private lines: LinesPolicy | undefined;
  get revision(): string {
    return `${this.version}:${this.parent?.revision ?? ""}`;
  }

  constructor(options: PermissionEngineOptions = {}, parent?: PermissionEngine) {
    this.rules = structuredClone(options.rules ?? []);
    this.destructive = options.destructive ?? parent?.destructive ?? "ask";
    this.now = options.now ?? Date.now;
    this.onRemember = options.onRemember;
    this.parent = parent;
    this.grantEpoch = options.grantEpoch;
    this.lines = options.lines;
  }
  linesPolicy(sessionId: string | undefined): LinesPolicy | undefined {
    return this.lines?.owns(sessionId) ? this.lines : this.parent?.linesPolicy(sessionId);
  }

  /** Security changes apply to the next action in an already running session. */
  replaceRules(
    options: Pick<PermissionEngineOptions, "rules" | "destructive" | "grantEpoch" | "lines">,
  ): void {
    this.lines = options.lines;
    if (
      this.grantEpoch &&
      options.grantEpoch === this.grantEpoch &&
      permissionPolicyKey({
        rules: options.rules ?? [],
        destructive: options.destructive ?? "ask",
      }) === permissionPolicyKey({ rules: this.rules, destructive: this.destructive })
    )
      return;
    for (const controller of this.saving.values())
      controller.abort(new Error("Permission policy changed while saving the grant"));
    this.rules = structuredClone(options.rules ?? []);
    this.destructive = options.destructive ?? this.parent?.destructive ?? "ask";
    this.grantEpoch = options.grantEpoch;
    this.sessionGrants.clear();
    this.directoryGrants.clear();
    this.version += 1;
    this.notify();
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    const parent = this.parent?.subscribe(listener);
    return () => {
      this.listeners.delete(listener);
      parent?.();
    };
  }

  private notify(): void {
    for (const listener of this.listeners) listener();
  }

  check(request: PermissionRequest): PermissionDecision {
    return this.evaluate(request, false);
  }
  decide(request: PermissionRequest): PermissionDecision {
    return this.evaluate(request, true);
  }
  isUnconditionallyDenied(action: PermissionAction, tool: string, cwd: string): boolean {
    if (this.parent?.isUnconditionallyDenied(action, tool, cwd)) return true;
    const own = this.actionPolicy({ action, tool, cwd, safety: "unbounded" });
    if (own.policy !== "deny") return false;
    return !hasScopedPermitRule(this.rules, action, tool, cwd);
  }

  private evaluate(request: PermissionRequest, createApproval: boolean): PermissionDecision {
    const inherited = this.parent?.check(request);
    if (inherited?.policy === "deny")
      return { policy: "deny", reason: `Parent permission: ${inherited.reason}` };
    const paths = request.paths?.length ? request.paths : [request.path];
    const actions = paths.map((path) => this.actionPolicy(request, path));
    const denied = actions.find((entry) => entry.policy === "deny");
    if (denied) return denied;
    const risks = (request.risks ?? []).map((risk) => ({
      risk,
      ...this.riskPolicy(request, risk.id, paths),
    }));
    const blocked = risks.find((entry) => entry.policy === "deny");
    if (blocked)
      return {
        policy: "deny",
        reason: `${blocked.risk.label}: denied by rule. ${blocked.risk.detail}`,
      };
    const action = actions.reduce(
      (strict, entry) => (ORDER[entry.policy] > ORDER[strict.policy] ? entry : strict),
      { policy: "auto", reason: "Allowed automatically." } as PermissionDecision,
    );
    const key = permissionRequestKey(request);
    const granted =
      request.sessionId !== undefined && this.sessionGrants.get(request.sessionId)?.has(key);
    const askedRisks = risks.filter((entry) => entry.policy === "ask").map((entry) => entry.risk);
    const humanOnly =
      inherited?.humanOnly === true ||
      actions.some((entry) => entry.humanOnly) ||
      risks.some((entry) => entry.humanOnly);
    if (granted && inherited?.policy !== "ask" && !humanOnly)
      return { policy: "allow", reason: "Exact operation approved by the user for this session." };
    const needsAction = action.policy === "ask" || inherited?.policy === "ask";
    if (!needsAction && askedRisks.length === 0) return action;
    const asks = [
      ...actions.filter((entry) => entry.policy === "ask"),
      ...(inherited?.policy === "ask" ? [inherited] : []),
    ];
    const metadata = {
      ...(humanOnly ? { humanOnly: true } : {}),
      ...(!humanOnly &&
      askedRisks.length === 0 &&
      asks.length > 0 &&
      asks.every((entry) => entry.review === true)
        ? { review: true }
        : {}),
    };
    const reason = [
      needsAction
        ? inherited?.policy === "ask"
          ? `Parent permission: ${inherited.reason}`
          : action.reason
        : "",
      ...askedRisks.map((risk) => `${risk.label}: ${risk.detail}`),
    ]
      .filter(Boolean)
      .join(" ");
    if (!createApproval) return { policy: "ask", reason, ...metadata };
    const approval: PendingApproval = {
      id: newId("approval"),
      createdAt: this.now(),
      request: structuredClone(request),
      reason,
      askedAction: needsAction,
      askedRisks: askedRisks.map((risk) => risk.id),
      ...(humanOnly ? { humanOnly: true } : {}),
    };
    this.pendingApprovals.set(approval.id, approval);
    return { policy: "ask", reason, approvalId: approval.id, ...metadata };
  }
  private actionPolicy(request: PermissionRequest, path?: string): PermissionDecision {
    const refused = path
      ? this.lines?.owns(request.sessionId) && this.lines.refuse(request, path)
      : undefined;
    if (refused) return refused;
    const matches = [
      ...this.rules,
      ...(this.linesPolicy(request.sessionId)?.rules ?? []),
      ...(this.directoryGrants.get(request.sessionId ?? "") ?? []),
      ...(request.action === "external_path"
        ? (this.parent?.sharedDirectoryRules(request.sessionId ?? "") ?? [])
        : []),
    ].filter((rule) => rule.risk === undefined && matchesPermissionRule(rule, request, path));
    // Full access answers provider protection, but never a background desktop request.
    const full = request.humanOnly && this.fullAccess && request.tool !== "desktop";
    const effective = full ? { ...request, humanOnly: false } : request;
    return resolveActionRule(matches, effective, explainRule);
  }
  private get fullAccess(): boolean {
    if (this.parent) return this.parent.fullAccess;
    const baseline = this.rules.filter(isBaselineRule);
    return (
      this.destructive === "allow" &&
      baseline.length > 0 &&
      baseline.every((rule) => rule.policy === "allow")
    );
  }
  private sharedDirectoryRules(sessionId: string): PermissionRule[] {
    return [
      ...[...this.rules, ...(this.lines?.owns(sessionId) ? this.lines.rules : [])].filter(
        (rule) =>
          rule.action === "external_path" &&
          rule.policy === "allow" &&
          !rule.tool &&
          !rule.requestKey &&
          !rule.risk,
      ),
      ...(this.directoryGrants.get(sessionId) ?? []),
      ...(this.parent?.sharedDirectoryRules(sessionId) ?? []),
    ];
  }

  private specificity(rule: PermissionRule): number {
    return ruleSpecificity(rule);
  }

  private riskPolicy(
    request: PermissionRequest,
    risk: string,
    paths: (string | undefined)[],
  ): Pick<PermissionDecision, "policy" | "humanOnly"> {
    const policies = paths.map((path) => {
      const matching = this.rules.filter(
        (rule) => rule.risk === risk && matchesPermissionRule(rule, request, path),
      );
      if (matching.some((rule) => rule.policy === "deny")) return { policy: "deny" as const };
      if (matching.some((rule) => rule.policy === "ask" && rule.checkpoint))
        return { policy: "ask" as const, humanOnly: true };
      matching.sort(
        (a, b) => this.specificity(b) - this.specificity(a) || ORDER[b.policy] - ORDER[a.policy],
      );
      return { policy: matching[0]?.policy ?? this.destructive };
    });
    return {
      policy: policies.reduce<PermissionPolicy>(
        (a, b) => (ORDER[b.policy] > ORDER[a] ? b.policy : a),
        "auto",
      ),
      ...(policies.some((entry) => entry.humanOnly) ? { humanOnly: true } : {}),
    };
  }

  /** Current directory leases shared with delegated roles; rule changes revoke them immediately. */
  externalRoots(sessionId: string | undefined, cwd: string): string[] {
    const own = [...this.rules, ...(this.directoryGrants.get(sessionId ?? "") ?? [])]
      .filter(
        (rule) =>
          rule.action === "external_path" &&
          rule.policy === "allow" &&
          rule.pathPrefix &&
          !rule.tool &&
          !rule.requestKey,
      )
      .flatMap((rule) => (rule.pathPrefix ? [rule.pathPrefix] : []));
    return [...new Set([...own, ...(this.parent?.externalRoots(sessionId, cwd) ?? [])])].filter(
      (path) => {
        const absolute = permissionPath(path, cwd);
        if (permissionPath(canonicalPath(absolute), cwd) !== absolute) return false;
        const decision = this.check({
          action: "external_path",
          tool: "directory",
          path,
          cwd,
          safety: "bounded",
          ...(sessionId ? { sessionId } : {}),
        });
        return (decision.policy === "allow" || decision.policy === "auto") && !decision.humanOnly;
      },
    );
  }

  externalDeniedRoots(cwd: string): string[] {
    return [
      ...new Set([
        ...this.rules
          .filter(
            (rule) =>
              rule.action === "external_path" &&
              rule.policy === "deny" &&
              rule.pathPrefix &&
              !rule.tool &&
              !rule.requestKey &&
              !rule.risk,
          )
          .flatMap((rule) => (rule.pathPrefix ? [permissionPath(rule.pathPrefix, cwd)] : [])),
        ...(this.parent?.externalDeniedRoots(cwd) ?? []),
      ]),
    ];
  }

  pending(): PendingApproval[] {
    return structuredClone([...this.pendingApprovals.values()]);
  }

  cancel(id: string): void {
    this.saving.get(id)?.abort(new Error("Permission approval was cancelled"));
    this.pendingApprovals.delete(id);
    this.decisions.delete(id);
  }

  approve(id: string, choice: ApprovalChoice, feedback?: string): ApprovalDecision | undefined {
    const approval = this.pendingApprovals.get(id);
    if (!approval) return undefined;
    this.pendingApprovals.delete(id);
    const current = this.check(approval.request);
    if (current.policy === "deny") choice = "deny";
    else if (
      (approval.humanOnly || current.humanOnly) &&
      (choice === "allow_session" || choice === "allow_always")
    )
      choice = "allow_once";
    const decision: ApprovalDecision = {
      id,
      request: structuredClone(approval.request),
      choice,
      createdAt: approval.createdAt,
      resolvedAt: this.now(),
      stale: false,
    };
    if (feedback !== undefined) decision.feedback = feedback;
    if (choice === "allow_session" && approval.request.sessionId) {
      this.grantSession(approval.request);
    }
    if (choice === "allow_always") {
      const rule: PermissionRule =
        approval.request.action === "external_path" && approval.request.path
          ? {
              action: "external_path",
              pathPrefix: approval.request.path,
              policy: "allow",
              note: "Directory access approved by the user",
            }
          : {
              action: approval.request.action,
              tool: approval.request.tool,
              requestKey: permissionRequestKey(approval.request),
              target: grantLabel(approval.request),
              cwd: approval.request.cwd,
              policy: "allow",
              note: "Exact operation approved by the user",
            };
      const rules = [rule, ...(approval.askedRisks ?? []).map((risk) => ({ ...rule, risk }))];
      // Without a persistence port the pure engine is synchronous (tests and embedded callers).
      if (!this.onRemember && !this.parent) this.rules.push(...rules);
      else decision.persistence = this.saveRules(id, rules, new AbortController());
    }
    this.decisions.set(id, decision);
    if (choice === "allow_always" && !decision.persistence) this.notify();
    return decision;
  }

  private grantSession(request: PermissionRequest): void {
    if (!request.sessionId) return;
    if (request.action === "external_path" && request.path) {
      const grants = this.directoryGrants.get(request.sessionId) ?? [];
      if (!grants.some((rule) => rule.pathPrefix === request.path))
        grants.push({ action: "external_path", pathPrefix: request.path, policy: "allow" });
      this.directoryGrants.set(request.sessionId, grants);
    } else {
      const grants = this.sessionGrants.get(request.sessionId) ?? new Set<string>();
      grants.add(permissionRequestKey(request));
      this.sessionGrants.set(request.sessionId, grants);
    }
    this.parent?.grantSession(request);
    this.notify();
  }

  private get policyIdentity(): string {
    return permissionPolicyKey({
      rules: this.rules,
      destructive: this.destructive,
      parent: this.parent?.policyIdentity,
      epoch: this.grantEpoch,
    });
  }

  /** Capture only an effective session grant, using the shared authority's policy identity. */
  sessionGrant(request: PermissionRequest): SessionGrant | undefined {
    if (this.parent) return this.parent.sessionGrant(request);
    if (!request.sessionId || this.check(request).policy !== "allow") return undefined;
    return sessionGrantFor({ ...request, sessionId: request.sessionId }, this.policyIdentity);
  }

  /** Replays a human grant only in the same chat and unchanged policy; denies always win. */
  restoreSessionGrant(value: unknown, owner: string): boolean {
    if (this.parent) return this.parent.restoreSessionGrant(value, owner);
    const parsed = SessionGrantSchema.safeParse(value);
    if (
      !parsed.success ||
      parsed.data.owner !== owner ||
      parsed.data.policy !== this.policyIdentity
    )
      return false;
    const grant = parsed.data;
    if (grant.kind === "directory") {
      if (permissionPath(canonicalPath(grant.path), grant.cwd) !== grant.path) return false;
      const request: PermissionRequest = {
        action: "external_path",
        tool: "directory",
        cwd: grant.cwd,
        path: grant.path,
        sessionId: owner,
        safety: "bounded",
      };
      const decision = this.check(request);
      if (decision.policy === "deny" || decision.humanOnly) return false;
      this.grantSession(request);
    } else {
      const grants = this.sessionGrants.get(owner) ?? new Set<string>();
      grants.add(grant.requestKey);
      this.sessionGrants.set(owner, grants);
      this.notify();
    }
    return true;
  }

  private async saveRules(
    id: string,
    rules: PermissionRule[],
    controller: AbortController,
  ): Promise<void> {
    this.saving.set(id, controller);
    const revision = this.revision;
    try {
      const additions = rules.filter(
        (rule) =>
          !this.rules.some(
            (known) =>
              known.requestKey === rule.requestKey &&
              known.risk === rule.risk &&
              known.policy === rule.policy &&
              known.action === rule.action &&
              known.pathPrefix === rule.pathPrefix &&
              known.tool === rule.tool &&
              known.cwd === rule.cwd,
          ),
      );
      if (this.parent) await this.parent.saveRules(id, rules, controller);
      else if (additions.length)
        await this.onRemember?.(structuredClone(additions), controller.signal);
      controller.signal.throwIfAborted();
      if (revision !== this.revision)
        throw new Error("Permission policy changed while saving the grant");
      this.rules.push(...additions);
      this.notify();
    } finally {
      if (this.saving.get(id) === controller) this.saving.delete(id);
    }
  }

  approveAll(choice: ApprovalChoice = "allow_once"): ApprovalDecision[] {
    return [...this.pendingApprovals.keys()].flatMap((id) => this.approve(id, choice) ?? []);
  }
  denyAll(): ApprovalDecision[] {
    return this.approveAll("deny");
  }

  expireOlderThan(ms: number): PendingApproval[] {
    const cutoff = this.now() - ms;
    const expired: PendingApproval[] = [];
    for (const approval of this.pendingApprovals.values()) {
      if (approval.createdAt > cutoff) continue;
      this.pendingApprovals.delete(approval.id);
      this.decisions.set(approval.id, {
        id: approval.id,
        request: approval.request,
        choice: "deny",
        createdAt: approval.createdAt,
        resolvedAt: this.now(),
        stale: true,
      });
      expired.push(approval);
    }
    for (const [id, decision] of this.decisions)
      if (decision.resolvedAt <= cutoff) this.decisions.set(id, { ...decision, stale: true });
    return expired;
  }

  consumeDecision(id: string): ApprovalDecision | undefined {
    const decision = this.decisions.get(id);
    this.decisions.delete(id);
    return decision;
  }
}

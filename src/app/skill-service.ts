import type { ModelChoice } from "../../shared/model-choice";
import type { HarnessConfig } from "../config/schema";
import type { Event, Usage } from "../core/types";
import { createProvider } from "../providers/registry";
import type { PermissionEngine } from "../security/permissions";
import type { SkillModel } from "../skills/inference";
import type { Skill } from "../skills/schema";
import type { SkillActivations, SkillFinder } from "../skills/tool";
import { configSecrets } from "./provider-secrets";
import { maxOutputTokens } from "./provider-state";
import { usagePrice } from "./session-config";
import { type sessionModels, validateModelChoice, withModelChoice } from "./session-models";
import type { SessionStorage } from "./session-storage";
import { SkillCards } from "./skill-cards";
import { SkillScout } from "./skill-scout";

export interface SkillServiceAccess {
  cwd: string;
  config(): HarnessConfig;
  models: Pick<ReturnType<typeof sessionModels>, "config" | "conversation">;
  skills(): readonly Skill[];
  activations: SkillActivations;
  permissions(): PermissionEngine;
  logs: Pick<SessionStorage, "persist" | "read">;
  publish(event: Event): void;
}

function skillModel(config: HarnessConfig): SkillModel {
  return {
    provider: createProvider({ ...config, failover: { enabled: false, providers: [] } }).provider,
    providerId: config.provider,
    model: config.model,
    reasoning: config.reasoning,
    variant: config.variant,
    maxOutputTokens: maxOutputTokens(config),
  };
}

/** Background choice of skills and the metadata that makes the choice accurate. */
export function skillService(access: SkillServiceAccess) {
  const trusted = () => access.skills().filter((skill) => skill.trust === "trusted");
  const enabled = () => access.config().skills?.scout?.enabled ?? true;
  const cards = new SkillCards({
    enabled,
    skills: trusted,
    target(choice: ModelChoice) {
      const config = access.config();
      validateModelChoice(config, choice);
      const selected = withModelChoice(config, choice);
      return { ...skillModel(selected), price: usagePrice(selected) };
    },
  });
  const scout = new SkillScout({
    enabled,
    skills: trusted,
    cards: (skills) => cards.lookup(skills),
    activations: access.activations,
    target(sessionId) {
      const chat = access.models.config(access.config(), sessionId);
      const chosen = chat.skills?.scout?.model;
      if (chosen) return skillModel(withModelChoice(chat, chosen));
      // The role that answers first is the fast one; its choice should not wait for long reasoning.
      const talker = access.models.conversation(chat, sessionId)
        ? chat.conversation?.talker
        : undefined;
      const config = talker ? withModelChoice(chat, talker) : chat;
      return skillModel({ ...config, reasoning: talker?.reasoning ?? "none" });
    },
    permitted(skill, sessionId) {
      const decision = access.permissions().check({
        action: "skill",
        tool: "skill",
        cwd: access.cwd,
        sessionId,
        args: { name: skill.name },
        safety: "bounded",
      });
      return (decision.policy === "allow" || decision.policy === "auto") && !decision.humanOnly;
    },
    events: (sessionId) => access.logs.read(sessionId),
    account(sessionId, target, usage: Usage, durationMs) {
      const event: Event = {
        type: "usage",
        sessionId,
        usage,
        purpose: "small_tasks",
        provider: target.providerId,
        model: target.model,
        durationMs,
      };
      void access.logs.persist(event).catch(() => undefined);
      access.publish(event);
    },
    secrets: () => configSecrets(access.config()),
  });
  const find: SkillFinder = (sessionId, need, signal) => scout.find(sessionId, need, signal);
  return {
    cards,
    scout,
    find,
    dispose: () => Promise.all([scout.dispose(), cards.dispose()]),
  };
}

export type SkillService = ReturnType<typeof skillService>;

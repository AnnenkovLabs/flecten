import { type AgentCard, type CardFinding, readCard } from "../../../../shared/agent-cards";
import { REVIEW_SEVERITIES } from "../../../../shared/review";
import type { RunAction } from "../types";

/** The card a finished call draws; unfinished, failed and unreadable calls draw none. */
export function actionCard(action: RunAction): AgentCard | undefined {
  return action.state === "succeeded"
    ? readCard(action.tool, action.detail?.resultData)
    : undefined;
}

/** The first chapter a run marked names its stop in the timeline. */
export function chapterTitle(actions: readonly RunAction[]): string | undefined {
  for (const action of actions) {
    const card = actionCard(action);
    if (card?.kind === "chapter_card") return card.title;
  }
  return undefined;
}

/** What is true about the module decides first, then what is happening, then what can be done. */
export function moduleState(facts: {
  installed: boolean;
  installing: boolean;
  error: string | undefined;
  listed: boolean;
  loading: boolean;
}): "installed" | "installing" | "failed" | "install" | "loading" | "unlisted" {
  if (facts.installed) return "installed";
  if (facts.installing) return "installing";
  if (facts.error) return "failed";
  if (facts.listed) return "install";
  return facts.loading ? "loading" : "unlisted";
}

export function chatState(facts: {
  exists: boolean | undefined;
  starting: boolean;
  error: string | undefined;
}): "open" | "starting" | "failed" | "checking" | "start" {
  if (facts.exists) return "open";
  if (facts.starting) return "starting";
  if (facts.error) return "failed";
  return facts.exists === undefined ? "checking" : "start";
}

export function bySeverity(findings: readonly CardFinding[]): CardFinding[] {
  return [...findings].sort(
    (a, b) => REVIEW_SEVERITIES.indexOf(a.severity) - REVIEW_SEVERITIES.indexOf(b.severity),
  );
}

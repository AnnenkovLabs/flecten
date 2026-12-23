// The two places a waiting plan can go besides this chat: a new chat, and an Atlas page.
import type { PlanDocument } from "../../../shared/plan";
import { suggestedChats } from "./agent-cards/chats.svelte";
import { requestAgent } from "./desktop";
import { t } from "./i18n.svelte";
import type { ProviderInfo } from "./types";

/** What starting elsewhere needs from the chat the plan waits in. */
export interface PlanStart {
  providers: ProviderInfo[];
  provider: string;
  model: string;
  /** A project is open, so Atlas has a project space. */
  project: boolean;
}

export interface PlanModel {
  provider: string;
  model: string;
}

/** Characters a file or an Atlas page name may not hold. */
const UNSAFE = new Set('/\\:*?"<>|#[]^');

const fileName = (title: string) =>
  [...title]
    .map((char) => (UNSAFE.has(char) || char < " " ? " " : char))
    .join("")
    .trim()
    .slice(0, 80);

/** Starts a chat that gets the whole plan as its brief, and returns its id. */
export async function startWithPlan(
  plan: PlanDocument,
  model: PlanModel | undefined,
): Promise<string> {
  const id = `s_${crypto.randomUUID()}`;
  if (model) await requestAgent({ type: "model.set", sessionId: id, ...model });
  const brief = `${t("Carry out this plan. It is saved at {0}.", [plan.path])}\n\n# ${plan.title}\n\n${plan.text}`;
  if (!(await suggestedChats.start(id, plan.title, brief)))
    throw new Error(suggestedChats.errors[id] ?? t("The chat did not start."));
  return id;
}

export async function savePlanToAtlas(
  plan: PlanDocument,
  space: "project" | "personal",
): Promise<void> {
  await requestAgent({
    type: "atlas.write",
    space,
    path: `plans/${fileName(plan.title)} ${plan.path.slice(-11, -3)}.md`,
    text: `---\ntype: plan\n---\n\n# ${plan.title}\n\n${plan.text}\n`,
    expectedRevision: null,
  });
}

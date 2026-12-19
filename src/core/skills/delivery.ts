import type { LoopOptions } from "../loop/types";
import type { Message } from "../types";

/** One delivery may use this share of the role's context; larger skills stay loadable by name. */
const DELIVERY_SHARE = 0.15;

/** Append only, so skills that arrive in the middle of a run keep the cached prefix intact. */
export async function deliverSkills(messages: Message[], options: LoopOptions): Promise<void> {
  const window = Math.min(options.contextWindow, options.workingSetTokens ?? options.contextWindow);
  const delivery = await options.skills?.beforeTurn(
    options.toolContext.sessionId,
    messages,
    Math.floor(window * DELIVERY_SHARE),
  );
  if (!delivery) return;
  messages.push({
    role: "user",
    content: delivery.text,
    synthetic: true,
    skillReferences: delivery.references,
  });
  options.emit({
    type: "notice.applied",
    text: delivery.text,
    skillReferences: delivery.references,
  });
}

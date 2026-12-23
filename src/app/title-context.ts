import { isHuman } from "../../shared/actor";
import type { Event, LeafSessionEvent } from "../core/types";

export function isUserPromptStart(
  event: Event,
): event is Extract<LeafSessionEvent, { type: "session.started" }> {
  return (
    event.type === "session.started" &&
    !event.internal &&
    !event.resumed &&
    !event.continuation &&
    isHuman(event.actor) &&
    event.prompt.trim().length > 0
  );
}

/** What a chat was asked and what it answered, cut down to what names it. */
export function collectTitleContext(
  events: readonly Event[],
  currentPrompt: string,
): { prompts: string[]; summaries: string[]; customTitle: boolean } {
  const prompts: string[] = [];
  const summaries: string[] = [];
  let customTitle = false;

  for (const event of events) {
    if (event.type === "session.titled" && event.source === "user") {
      customTitle = true;
    } else if (isUserPromptStart(event)) {
      prompts.push(event.prompt.trim().slice(0, 400));
    } else if (event.type === "message.finished") {
      const text = (event.display?.summary ?? event.summary ?? event.text).trim();
      if (text) summaries.push(text.slice(0, 400));
    } else if (event.type === "context.compacted") {
      const text = (event.displaySummary ?? event.summary).trim();
      if (text) summaries.push(text.slice(0, 400));
    } else if (event.type === "session.finished" && event.result.summary?.trim()) {
      summaries.push(event.result.summary.trim().slice(0, 400));
    }
  }

  const trimmedCurrent = currentPrompt.trim().slice(0, 400);
  if (trimmedCurrent && prompts[prompts.length - 1] !== trimmedCurrent) {
    prompts.push(trimmedCurrent);
  }
  return { prompts, summaries, customTitle };
}

export function buildTitleInput(prompts: readonly string[], summaries: readonly string[]): string {
  const sections: string[] = [];
  if (prompts.length > 0) {
    const selected = prompts.slice(-5);
    sections.push(
      `User prompts:\n${selected.map((prompt, index) => `${index + 1}. ${prompt}`).join("\n")}`,
    );
  }
  if (summaries.length > 0) {
    const selected = summaries.slice(-5);
    sections.push(
      `Agent summaries:\n${selected.map((summary, index) => `${index + 1}. ${summary}`).join("\n")}`,
    );
  }
  return sections.join("\n\n");
}

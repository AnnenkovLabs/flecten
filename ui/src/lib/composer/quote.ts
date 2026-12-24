import { chatAt } from "../run/chat-scope";
import { focusComposer } from "../ui-polish";
import { composerDrafts, joinDocs, openComposerDraft, writeComposerDraft } from "./drafts.svelte";
import type { MentionSpan } from "./prompt-document";

const MAX_LABEL = 40;
/** The core accepts no more in one attached context. */
const MAX_TEXT = 60_000;

/** Puts a selected passage into the message being written as a tag that carries the passage. */
export function quoteInPrompt(source: string, passage: string): void {
  const text = passage.trim().slice(0, MAX_TEXT);
  if (!text) return;
  // A passage selected in a side chat is quoted there.
  const chat = chatAt(globalThis.document?.getSelection?.()?.anchorNode);
  const task = chat ? openComposerDraft(chat) : composerDrafts.task;
  const line = text.split("\n", 1)[0]?.trim() ?? "";
  const label = line.length > MAX_LABEL ? `${line.slice(0, MAX_LABEL - 1).trimEnd()}…` : line;
  const draft = composerDrafts.documents[task] ?? { text: "", mentions: [] };
  const gap = !draft.text ? "" : draft.doc ? "\n\n" : draft.text.at(-1)?.trim() ? " " : "";
  const mention = (start: number): MentionSpan => ({
    start,
    end: start + label.length + 1,
    path: label,
    kind: "selection",
    label,
    context: { kind: "selection", source, label, text },
  });
  const quote = `@${label} `;
  writeComposerDraft(
    `${draft.text}${gap}${quote}`,
    [...draft.mentions, mention(draft.text.length + gap.length)],
    task,
    draft.doc && joinDocs(draft, { text: quote, mentions: [mention(0)] }),
  );
  composerDrafts.insertion += 1;
  focusComposer(chat);
}

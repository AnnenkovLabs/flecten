import { z } from "zod";
import { composerDrafts, composerTaskKey, writeComposerDraft } from "../composer/drafts.svelte";
import type { MentionSpan } from "../composer/prompt-document";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import { focusComposer } from "../ui-polish";
import { validRepo } from "./github.svelte";
import type { LinesStore } from "./store.svelte";

/** Everything in the event comes from a link outside the app, so it is checked before anything uses it. */
const linkSchema = z.object({
  lineId: z
    .string()
    .min(1)
    .max(40)
    .refine(
      (id) =>
        !id.startsWith("-") &&
        [...id].every((char) => "abcdefghijklmnopqrstuvwxyz0123456789-".includes(char)),
    ),
  repo: z.string().refine(validRepo),
  number: z.number().int().positive().max(999_999_999),
  comment: z.number().int().positive().max(999_999_999_999_999),
});

/**
 * A "Fix in Flecten" link: opens the line's chat and leaves "Fix this" with the comment attached in the composer.
 * It never sends; the person does.
 */
export async function openLineLink(lines: LinesStore, event: unknown) {
  const link = linkSchema.safeParse(event);
  if (!link.success) return toast.error(t("This GitHub link is not valid."));
  const { lineId, repo, number, comment } = link.data;
  await lines.ready();
  const item = lines.find(lineId);
  if (!item) return toast.error(t("That line does not exist any more."));
  await lines.open(item.sessionId);
  if (lines.current?.line.id !== lineId) return;
  let found: Awaited<ReturnType<typeof lines.github.comment>>;
  try {
    found = await lines.github.comment(lineId, repo, comment);
  } catch {
    return toast.error(t("Could not load that GitHub comment."));
  }
  if (!URL.canParse(found.url) || new URL(found.url).hostname !== "github.com")
    return toast.error(t("Could not load that GitHub comment."));
  const label = `${repo}#${number}`;
  const key = composerTaskKey(item.sessionId);
  const before = composerDrafts.documents[key];
  const prefix = before?.text ? `${before.text}\n\n` : "";
  const chip: MentionSpan = {
    start: prefix.length,
    end: prefix.length + 1 + found.url.length,
    path: found.url,
    kind: "pull-request",
    label,
    context: {
      kind: "pull-request",
      source: found.url,
      label,
      text: `Comment by ${found.author} on ${label}:\n\n${found.text}`.slice(0, 60_000),
    },
  };
  writeComposerDraft(
    `${prefix}@${found.url} ${t("Fix this")}`,
    [...(before?.mentions ?? []), chip],
    key,
  );
  composerDrafts.insertion += 1;
  focusComposer();
}

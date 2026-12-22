import { extname } from "node:path";
import { z } from "zod";
import { InlineImagesSchema } from "../../shared/inline-images";
import {
  type LinesContext,
  LinesContextSchema,
  LinesMessageOriginSchema,
} from "../../shared/lines";
import { fence } from "../app/review/text";
import { localDateTime } from "../util/local-time";
import type { Journal } from "./ledger";

export const Send = z.object({
  text: z.string(),
  origin: LinesMessageOriginSchema,
  context: LinesContextSchema.extend({ text: z.string() }).array(),
  attachments: z.array(z.string().min(1).max(4096)).max(100).default([]),
  inlineImages: InlineImagesSchema.default([]),
});
export function attached(context: LinesContext) {
  const { kind, project, path, sessionId, title, text } = context;
  const language =
    kind === "page" ? "markdown" : kind === "chat" ? "" : extname(path ?? "").slice(1);
  return [
    `## Attached: ${kind}`,
    [project, path ?? sessionId, title].filter(Boolean).join(" · "),
    fence(text, language),
  ].join("\n");
}

/** The person's own messages for a task brief, with the files they sent along. */
export function personMessages(journal: Journal[], ids: string[] = []) {
  const entries = ids.map((id) => {
    const entry = journal.find((e) => e.id === id && e.origin);
    if (!entry) throw new Error("Unknown person message: " + id);
    return entry;
  });
  const said = entries.map((e) => localDateTime(Date.parse(e.at)) + "\n" + e.text);
  return {
    said: said.length ? "\n\n## Messages from the person\n\n" + said.join("\n\n") : "",
    files: [...new Set(entries.flatMap((e) => e.attachments ?? []))],
  };
}

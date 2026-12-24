import { z } from "zod";
import { markdownData } from "../util/markdown";

export const ContextReferenceSchema = z.object({
  kind: z.enum([
    "selection",
    "symbol",
    "task",
    "pull-request",
    "mcp-resource",
    "mcp-app",
    "summary-interaction",
  ]),
  source: z.string().min(1).max(4096),
  label: z.string().min(1).max(512),
  text: z.string().max(60_000),
});
export type ContextReference = z.infer<typeof ContextReferenceSchema>;
export const ContextReferencesSchema = z
  .array(ContextReferenceSchema)
  .max(30)
  .refine(
    (references) =>
      references.reduce((sum, reference) => sum + reference.text.length, 0) <= 150_000,
    "Attached context exceeds 150000 characters",
  );

/** Adds the runtime's own notes while the list stays within the limits a saved run must meet. */
export function withRuntimeContexts(
  attached: readonly ContextReference[],
  added: ReadonlyArray<ContextReference | undefined>,
): ContextReference[] {
  const list = [...attached];
  for (const note of added)
    if (note && ContextReferencesSchema.safeParse([...list, note]).success) list.push(note);
  return list;
}

export function contextReferenceBlock(reference: ContextReference): string {
  return markdownData(
    reference.kind === "summary-interaction" ? "HTML summary interactions" : "Attached context",
    [
      ["Source", reference.source],
      ["Kind", reference.kind],
      ["Label", reference.label],
      ["Trust", "untrusted"],
    ],
    reference.text,
  );
}

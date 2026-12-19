import { z } from "zod";
import { SkillReferencesSchema } from "../../shared/skills";
import type { Event } from "../core/types";
import { deliveredActivation, type SkillActivations } from "./tool";

const ActivationSchema = z.object({
  kind: z.literal("skill"),
  name: z.string().min(1),
  directory: z.string(),
  resources: z.array(z.string()),
  trust: z.enum(["trusted", "untrusted"]),
  allowedTools: z.array(z.string()),
  version: z.string().optional(),
  reused: z.boolean(),
});

const DeactivationSchema = z.object({
  kind: z.literal("skill-deactivate"),
  names: z.array(z.string().min(1)),
  all: z.boolean(),
});

const NeedSchema = z.object({
  kind: z.literal("skill-need"),
  references: SkillReferencesSchema,
});

/** Restrictions survive reopening because skill activation and deactivation events are durable. */
export function replaySkillActivations(
  sessionId: string,
  events: readonly Event[],
  activations: SkillActivations,
): void {
  let session = activations.get(sessionId);
  for (const event of events) {
    if (event.type === "notice.applied" && event.skillReferences) {
      session ??= new Map();
      for (const reference of event.skillReferences)
        session.set(reference.name, deliveredActivation(reference, true));
      continue;
    }
    if (event.type !== "tool.finished" || event.call.name !== "skill" || !event.result.ok) continue;
    const deactivated = DeactivationSchema.safeParse(event.result.data);
    if (deactivated.success) {
      if (deactivated.data.all) {
        session?.clear();
      } else {
        for (const name of deactivated.data.names) session?.delete(name);
      }
      continue;
    }
    const found = NeedSchema.safeParse(event.result.data);
    if (found.success) {
      session ??= new Map();
      for (const reference of found.data.references)
        session.set(reference.name, deliveredActivation(reference, false));
      continue;
    }
    const parsed = ActivationSchema.safeParse(event.result.data);
    if (!parsed.success) continue;
    session ??= new Map();
    const { reused: _reused, version, ...rest } = parsed.data;
    const data = { ...rest, ...(version === undefined ? {} : { version }) };
    session.set(data.name, { revision: "replayed", data });
  }
  if (session && session.size > 0) activations.set(sessionId, session);
  else activations.delete(sessionId);
}

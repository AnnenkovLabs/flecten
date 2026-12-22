import { z } from "zod";
import type { InlineImage } from "../../../../shared/inline-images";
import {
  type LinesContext,
  type LinesFeedback,
  LinesInboxItemSchema,
  type LinesLineCreateSchema,
  type LinesLinePatchSchema,
  LinesLineSchema,
  type LinesMessageOrigin,
  type LinesSettingsPatchSchema,
  LinesSnoozeUntilSchema,
  LinesStateSchema,
  type LinesThread,
  type LinesWatch,
} from "../../../../shared/lines";
import type { LinesActionBatch } from "../../../../shared/lines-activity";
import { type QuestionAnswer, QuestionItemSchema } from "../../../../shared/question";
import { requestAgent } from "../desktop";

/** The note recorded when a thread is closed without a reason. */
export const closeNote = { done: "Marked done.", cancelled: "Dropped." } as const;
type Target = { lineId: string };
type Skill = Target & { name: string };
export type Identity = z.infer<typeof LinesLineCreateSchema> & { template?: string };
export type InboxResponse =
  | { approval: "allow_once" | "deny"; feedback?: string }
  | { answers: QuestionAnswer[] }
  | { thread: "done" | "cancelled"; reason: string };
type Inputs = {
  "lines.actions": LinesActionBatch;
  "lines.state": object;
  "lines.inbox.respond": { itemId: string; response: InboxResponse };
  "lines.read": Target & { unread: number; known: number };
  "lines.snooze": Target & { toolCallId: string; until: z.infer<typeof LinesSnoozeUntilSchema> };
  "lines.undo": Target & { entryId: string };
  "lines.send": Target & {
    text: string;
    context: LinesContext[];
    origin: LinesMessageOrigin;
    attachments?: string[];
    inlineImages?: InlineImage[];
  };
  "lines.line.create": Identity;
  "lines.line.update": { id: string; patch: z.infer<typeof LinesLinePatchSchema> };
  "lines.line.delete": { id: string };
  "lines.line.reorder": { ids: string[] };
  "lines.threads.save": Target & { thread: LinesThread };
  "lines.threads.close": Target & { id: string; status: "done" | "cancelled"; reason: string };
  "lines.watches.save": Target & { watch: LinesWatch };
  "lines.watches.delete": Target & { id: string };
  "lines.watches.run": Target & { id: string };
  "lines.settings.change": { patch: z.infer<typeof LinesSettingsPatchSchema> };
  "lines.pause": Partial<Target>;
  "lines.resume": Partial<Target>;
  "lines.feedback": Target & { toolCallId: string; value: LinesFeedback; reason?: string };
  "lines.skill.approve": Skill;
  "lines.skill.discard": Skill;
  "lines.github.state": object;
  "lines.github.connect": object;
  "lines.github.disconnect": object;
  "lines.github.login": { login: string };
  "lines.github.pulls": Target & { repo: string };
  "lines.github.comment": Target & { repo: string; id: number };
};
export type LinesCommand = { [K in keyof Inputs]: { type: K } & Inputs[K] }[keyof Inputs];

export type LinesChanged = { type: "lines.changed" } & (
  | z.infer<typeof LinesStateSchema>
  | { state: z.infer<typeof LinesStateSchema> }
);
export const linesCommands: ReadonlySet<string> = new Set([
  "lines.actions",
  "lines.state",
  "lines.inbox.respond",
  "lines.read",
  "lines.snooze",
  "lines.undo",
  "lines.send",
  "lines.line.create",
  "lines.line.update",
  "lines.line.delete",
  "lines.line.reorder",
  "lines.threads.save",
  "lines.threads.close",
  "lines.watches.save",
  "lines.watches.delete",
  "lines.watches.run",
  "lines.settings.change",
  "lines.pause",
  "lines.resume",
  "lines.feedback",
  "lines.skill.approve",
  "lines.skill.discard",
  "lines.github.state",
  "lines.github.connect",
  "lines.github.disconnect",
  "lines.github.login",
  "lines.github.pulls",
  "lines.github.comment",
] satisfies (keyof Inputs)[]);
const state = LinesStateSchema.extend({
  inbox: LinesInboxItemSchema.extend({ questions: QuestionItemSchema.array().optional() }).array(),
  templates: LinesStateSchema.shape.templates.element
    .extend({
      watches: z.object({ title: z.string() }).array().default([]),
    })
    .array(),
  snoozes: z
    .object({ lineId: z.string(), toolCallId: z.string(), until: LinesSnoozeUntilSchema })
    .array()
    .default([]),
});
export type Snapshot = z.infer<typeof state>;
export const snapshot = z.union([state, z.object({ state }).transform((r) => r.state)]);
const created = z.union([
  LinesLineSchema,
  z.object({ line: LinesLineSchema }).transform((r) => r.line),
]);
export async function createLine(input: Identity) {
  return created.parse(await requestAgent({ type: "lines.line.create", ...input }));
}

export function changedFields(before: object | undefined, after: object | undefined) {
  return Object.fromEntries(
    Object.entries(after ?? {}).filter(
      ([key, value]) =>
        JSON.stringify(value) !== JSON.stringify(before && Reflect.get(before, key)),
    ),
  );
}

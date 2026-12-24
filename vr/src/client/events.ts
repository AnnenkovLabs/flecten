import { z } from "zod";
import { DifficultySchema } from "../../../shared/difficulty";
import { ModelChoiceSchema } from "../../../shared/model-choice";
import { PendingQuestionSchema } from "../../../shared/question";
import { REASONING_EFFORTS } from "../../../shared/reasoning-effort";

/** The parts of protocol events the room reacts to, checked at the boundary. Everything else is ignored. */
const id = z.string();
const Call = z.object({ id, name: z.string(), args: z.unknown() });
const Pictures = z
  .array(z.looseObject({ id: z.string(), mediaType: z.string(), name: z.string().optional() }))
  .optional();
const Result = z.looseObject({ ok: z.boolean(), data: z.unknown(), attachments: Pictures });
const Texts = z.looseObject({ text: z.string().optional(), summary: z.string().optional() });

export const Approval = z.looseObject({
  id,
  action: z.string(),
  tool: z.string(),
  target: z.string(),
  humanOnly: z.boolean().optional(),
  risks: z.array(z.looseObject({ label: z.string() })).optional(),
});
export type Approval = z.infer<typeof Approval>;

export const State = z.looseObject({
  sessionId: id,
  running: z.boolean(),
  approvals: z.array(Approval),
  questions: z.array(PendingQuestionSchema).optional(),
});
export type State = z.infer<typeof State>;

const at = { sessionId: z.string().optional() };
export const Started = z.looseObject({
  type: z.literal("session.started"),
  ...at,
  prompt: z.string(),
  internal: z.boolean().optional(),
  continuation: z.boolean().optional(),
  attachments: Pictures,
  difficulty: DifficultySchema.optional(),
});
export const WorkerEvent = z.looseObject({
  type: z.literal("worker.event"),
  ...at,
  event: z.unknown(),
});
export const SessionEvent = z.discriminatedUnion("type", [
  Started,
  z.object({ type: z.literal("steer.applied"), ...at, text: z.string(), attachments: Pictures }),
  z.object({ type: z.literal("input.translated"), ...at }),
  z.object({ type: z.literal("message.delta"), ...at, text: z.string() }),
  z.object({ type: z.literal("message.reset"), ...at }),
  z.object({
    type: z.literal("message.finished"),
    ...at,
    text: z.string(),
    summary: z.string().optional(),
    toolCalls: z.array(z.unknown()),
    display: Texts.optional(),
  }),
  z.object({ type: z.literal("tool.started"), ...at, call: Call }),
  z.object({ type: z.literal("tool.explained"), ...at, callId: id, explanation: z.string() }),
  z.object({ type: z.literal("tool.finished"), ...at, call: Call, result: Result }),
  z.object({ type: z.literal("notice.applied"), ...at, attachments: Pictures }),
  z.object({ type: z.literal("approval.requested"), ...at, approval: Approval }),
  z.object({ type: z.literal("approval.resolved"), ...at, id }),
  z.object({ type: z.literal("question.requested"), ...at, question: PendingQuestionSchema }),
  z.object({ type: z.literal("question.resolved"), ...at, resolution: z.looseObject({ id }) }),
  z.object({
    type: z.literal("subagent.started"),
    ...at,
    subagent: z.looseObject({ id, name: z.string() }),
  }),
  z.object({ type: z.literal("subagent.event"), ...at, id, event: z.unknown() }),
  z.object({ type: z.literal("subagent.finished"), ...at, id }),
  WorkerEvent,
  z.object({ type: z.literal("session.state"), ...at, state: State }),
  z.object({
    type: z.literal("session.finished"),
    ...at,
    result: z.looseObject({ pass: z.boolean(), stopReason: z.string() }),
  }),
  z.object({ type: z.literal("error"), ...at, code: z.string() }),
]);
export type SessionEvent = z.infer<typeof SessionEvent>;
export type Call = z.infer<typeof Call>;
export type PictureRefs = z.infer<typeof Pictures>;

const Models = z.record(
  z.string(),
  z.looseObject({
    name: z.string().optional(),
    disabled: z.boolean().optional(),
    effortOf: z.string().optional(),
    reasoning: z.boolean().optional(),
    reasoningMode: z.enum(["effort", "budget", "toggle", "none"]).optional(),
    reasoningLevels: z.array(z.enum(REASONING_EFFORTS)).optional(),
  }),
);
export const WorkspaceInfo = z.looseObject({
  providers: z.array(z.looseObject({ id, name: z.string(), models: Models })),
  accessMode: z.enum(["agent", "confirm", "full", "custom"]),
  trustRequired: z.boolean(),
  trustAccepted: z.boolean(),
  projectRoot: z.string().nullish(),
  cwd: z.string(),
});
export const SetupInfo = WorkspaceInfo.extend(ModelChoiceSchema.shape);
export const SetupEvent = z.discriminatedUnion("type", [
  SetupInfo.extend({ type: z.literal("status") }),
  ModelChoiceSchema.loose().extend({ type: z.literal("model.selected"), sessionId: id }),
  z.looseObject({
    type: z.literal("context.usage"),
    sessionId: id,
    used: z.number(),
    window: z.number().positive(),
  }),
  Started,
  WorkerEvent,
]);

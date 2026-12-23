import { z } from "zod";
import { ActorSchema } from "./actor";
import { InlineImageSchema } from "./inline-images";
import { PendingQuestionSchema, QuestionResolutionSchema } from "./question";

export const SessionPhaseSchema = z.enum(["idle", "running", "writing", "stopped", "failed"]);
export type SessionPhase = z.infer<typeof SessionPhaseSchema>;

const contextSchema = z.object({
  kind: z.enum(["selection", "symbol", "task", "pull-request", "mcp-resource"]),
  source: z.string(),
  label: z.string(),
  text: z.string(),
});
const queueImageSchema = z.object({
  id: z.string().regex(/^[a-f0-9]{64}$/),
  mediaType: z.string(),
  bytes: z.number().int().positive(),
  name: z.string().optional(),
  inline: InlineImageSchema.extend({ adjacent: z.string().length(1).optional() }).optional(),
});
const queueSchema = z.object({
  id: z.string(),
  text: z.string(),
  mode: z.enum(["queue", "steer"]),
  actor: ActorSchema.optional(),
  orchestrator: z.string().optional(),
  state: z.enum(["pending", "sending", "sent", "cancelled"]),
  dispatchedAt: z.number().int().nonnegative().optional(),
  attachments: z.array(z.string()).optional(),
  images: z.array(queueImageSchema).optional(),
  contexts: z.array(contextSchema).optional(),
});
const approvalSchema = z.object({
  id: z.string(),
  action: z.string(),
  tool: z.string(),
  target: z.string(),
  reason: z.string(),
  humanOnly: z.boolean().optional(),
  risks: z.array(z.object({ id: z.string(), label: z.string(), detail: z.string() })).optional(),
  callId: z.string().optional(),
  createdAt: z.number(),
  expiresAt: z.number(),
  cwd: z.string().optional(),
  paths: z.array(z.string()).optional(),
  requestReason: z.string().optional(),
  grantLabel: z.string().optional(),
  actor: z.string().optional(),
  arguments: z.array(z.object({ name: z.string(), value: z.string() })).optional(),
});
const jobSchema = z.object({
  id: z.string(),
  command: z.string(),
  cwd: z.string(),
  status: z.enum(["running", "exited", "failed", "stopped"]),
  pid: z.number().nullable(),
  startedAt: z.number(),
  finishedAt: z.number().nullable(),
  durationMs: z.number(),
  exitCode: z.number().nullable(),
  signal: z.string().nullable(),
  timedOut: z.boolean(),
  logBytes: z.number(),
  error: z.string().nullable(),
});

/** One authoritative snapshot, versioned within a core handle's lifetime. */
export const SessionStateSchema = z.object({
  sessionId: z.string(),
  epoch: z.string(),
  revision: z.number().int().nonnegative(),
  phase: SessionPhaseSchema,
  running: z.boolean(),
  stopRequested: z.boolean().optional(),
  interrupted: z.boolean(),
  turns: z.number().int().nonnegative(),
  queue: z.array(queueSchema),
  approvals: z.array(approvalSchema),
  approvalResolutions: z
    .array(
      z.object({
        id: z.string(),
        choice: z.enum(["allow_once", "allow_session", "allow_always", "deny"]),
        by: z.enum(["user", "timeout", "aborted", "policy", "persistence"]),
      }),
    )
    .optional(),
  questions: z.array(PendingQuestionSchema).optional(),
  questionResolutions: z.array(QuestionResolutionSchema).optional(),
  /** Plan mode: nothing may be changed until the user approves a plan or ends it. */
  planning: z.boolean().optional(),
  jobs: z.array(jobSchema),
});
export type SessionState = z.infer<typeof SessionStateSchema>;

const EPOCH_ORDER_PREFIX = /^\d{15}-\d{8}-/;

/** A response captured before a newer event cannot roll state backwards. */
export function newerSessionState(
  current: SessionState | null,
  next: SessionState,
  retiredEpochs: ReadonlySet<string> = new Set(),
): boolean {
  if (retiredEpochs.has(next.epoch)) return false;
  if (!current || current.sessionId !== next.sessionId) return true;
  if (current.epoch !== next.epoch) {
    if (EPOCH_ORDER_PREFIX.test(current.epoch) && EPOCH_ORDER_PREFIX.test(next.epoch)) {
      return next.epoch > current.epoch;
    }
    return true;
  }
  return next.revision > current.revision;
}

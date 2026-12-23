import { z } from "zod";
import { ComputerErrorCodeSchema } from "../../shared/computers";
import { DAEMON_NAME } from "../../shared/daemon-protocol.cjs";
import { ProjectLocationSchema } from "../../shared/server";
import { PROBLEM_CODES } from "./problem";

/** `clients`: a runtime lives while someone is attached. `always`: until it is closed. */
export const RetentionSchema = z.enum(["clients", "always"]);
export type Retention = z.infer<typeof RetentionSchema>;

export const WorkspaceStateSchema = z.enum(["stopped", "starting", "running", "locked"]);
export type WorkspaceState = z.infer<typeof WorkspaceStateSchema>;

export const WorkspaceInfoSchema = z.object({
  id: z.string().min(1),
  cwd: z.string().min(1),
  projectless: z.boolean(),
  lines: z.literal(true).optional(),
  /** The linked server or the id of the computer that owns the folder. */
  location: ProjectLocationSchema.optional(),
  state: WorkspaceStateSchema,
  /** Open event streams and sockets. */
  clients: z.number().int().nonnegative(),
  /** Cursor of the newest message of the workspace. */
  cursor: z.number().int().nonnegative(),
  /** Cursor just before the first message of the current runtime start. */
  bootCursor: z.number().int().nonnegative(),
  pid: z.number().int().positive().optional(),
});
export type WorkspaceInfo = z.infer<typeof WorkspaceInfoSchema>;

export const OpenWorkspaceSchema = z
  .object({
    cwd: z.string().min(1).max(4096),
    projectless: z.boolean().optional(),
    location: ProjectLocationSchema.optional(),
  })
  .strict();
export type OpenWorkspace = z.infer<typeof OpenWorkspaceSchema>;

export const DaemonHelloSchema = z.object({
  name: z.literal(DAEMON_NAME),
  version: z.string().min(1),
  protocolVersion: z.number().int().positive(),
  epoch: z.string().min(1),
  pid: z.number().int().positive(),
  startedAt: z.string().min(1),
  owned: z.boolean(),
  retain: RetentionSchema,
  capabilities: z.object({
    transports: z.array(z.string()),
    resume: z.boolean(),
    remote: z.boolean().optional(),
    restart: z.boolean().optional(),
  }),
  limits: z.object({
    maxCommandBytes: z.number().int().positive(),
    replayEntries: z.number().int().positive(),
    replayChars: z.number().int().positive(),
  }),
});
export type DaemonHello = z.infer<typeof DaemonHelloSchema>;

export const WorkspaceReplySchema = z.object({ workspace: WorkspaceInfoSchema });
export const WorkspaceListSchema = z.object({ workspaces: z.array(WorkspaceInfoSchema) });

/** Problem details of a refused request; `code` is the stable part. */
export const ProblemSchema = z.object({
  status: z.number().int(),
  code: z.enum(PROBLEM_CODES),
  detail: z.string(),
  reason: ComputerErrorCodeSchema.optional(),
});

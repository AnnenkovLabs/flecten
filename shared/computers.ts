import { z } from "zod";
import { ComputerIdSchema, LinkErrorCodeSchema } from "./server";

export { ComputerIdSchema };

// Contract of working with several computers: the daemon of this computer keeps a connection to every
// added one, opens their folders as its own workspaces and tells the UI what happens there.

/** Why adding or reaching a computer failed, for the UI to translate. */
export const ComputerErrorCodeSchema = z.enum([
  ...LinkErrorCodeSchema.options,
  /** The address leads back to this computer. */
  "self",
  /** This computer is already in the list. */
  "known",
  /** `ssh` is not installed here. */
  "ssh_client",
  /** The host does not answer, or its name is unknown. */
  "ssh_unreachable",
  /** The host asks for a password or refused the key: Flecten only uses keys and the agent. */
  "ssh_login",
  /** The key of the host is new or changed, so a person has to confirm it in a terminal. */
  "ssh_host_key",
  /** Signed in, but Flecten is not on that computer yet; the same command with `install` sets it up. */
  "ssh_missing",
  /** Flecten is not running there and cannot be set up over SSH on this system. */
  "ssh_unsupported",
  "ssh_install",
  "ssh_start",
]);

/** `outdated`: it answers, but its Flecten is too old for this. `refused`: it removed this computer. */
export const ComputerStatusSchema = z.enum([
  "connecting",
  "online",
  "offline",
  "refused",
  "outdated",
]);

/** What a computer can do for another one. Checked by name, never by version. */
export const COMPUTER_FEATURES = ["move", "ports", "load", "chats"] as const;

/** One way to reach a computer. */
export const ComputerRouteSchema = z.object({
  kind: z.enum(["local", "lan", "tailscale", "ssh", "internet"]),
  /** Host, or the SSH destination. Shown, never parsed. */
  address: z.string(),
  secure: z.boolean(),
  /** In use right now. */
  active: z.boolean(),
  /** The computer told it by itself; the first one came from the person. */
  learned: z.boolean(),
});

export const ComputerLoadSchema = z.object({
  cores: z.number().int().positive(),
  /** Busy share of all cores, 0 to 1. */
  cpu: z.number().min(0).max(1),
  /** Free share of the memory, 0 to 1. */
  memory: z.number().min(0).max(1),
  /** Agents at work there. */
  running: z.number().int().nonnegative(),
});

export const ComputerSchema = z.object({
  id: ComputerIdSchema,
  /** The person's name for it, or the name it gave itself. */
  name: z.string().min(1).max(80),
  route: z.enum(["link", "ssh"]),
  /** Host of the link, or the SSH destination. Shown, never parsed. */
  address: z.string(),
  /** False when traffic travels over plain http in a local network. */
  secure: z.boolean(),
  status: ComputerStatusSchema,
  error: ComputerErrorCodeSchema.nullable(),
  version: z.string().nullable(),
  platform: z.string().nullable(),
  latencyMs: z.number().int().nonnegative().nullable(),
  lastSeenAt: z.string().nullable(),
  /** What its Flecten can do beyond folders and chats; empty for an older one. */
  features: z.array(z.string()),
  /** Every known way to it, the best one first. */
  routes: z.array(ComputerRouteSchema),
  load: ComputerLoadSchema.nullable(),
  /** Connected models there as `provider/model`; null when it never told them. */
  models: z.array(z.string()).nullable(),
  /** It is off or asleep and can be woken over the local network. */
  wakeable: z.boolean(),
  /** Grows whenever the folders `computers.projects` answers for this computer change. */
  revision: z.number().int().nonnegative(),
  /** The same for what runs there. */
  activityRevision: z.number().int().nonnegative(),
});

export const ComputersStateSchema = z.object({
  self: z.object({
    name: z.string(),
    version: z.string(),
    load: ComputerLoadSchema.nullable().default(null),
  }),
  computers: z.array(ComputerSchema),
});

/** What a chat over there is doing right now. A chat that does nothing is not listed. */
export const ComputerActivitySchema = z.object({
  cwd: z.string(),
  sessionId: z.string(),
  running: z.boolean(),
  approvals: z.number().int().nonnegative(),
  questions: z.number().int().nonnegative(),
});

/** A folder of another computer, in the shape `projects.list` answers for the folders of this one. */
export const ComputerProjectSchema = z.looseObject({
  path: z.string(),
  projectRoot: z.string().nullable(),
  name: z.string(),
  trust: z.enum(["unknown", "trusted", "untrusted"]),
  lines: z.boolean().optional(),
  lastOpenedAt: z.string().optional(),
  /** `host/owner/name` of its git origin: the same repository on two computers has the same value. */
  repository: z.string().nullable().optional(),
  sessions: z.array(z.looseObject({ id: z.string() })),
  error: z.string().optional(),
});

export const ComputerProjectsSchema = z.object({
  id: ComputerIdSchema,
  revision: z.number().int().nonnegative(),
  activityRevision: z.number().int().nonnegative(),
  projects: z.array(ComputerProjectSchema),
  activity: z.array(ComputerActivitySchema),
});

/** Folders inside one folder of another computer, for choosing a project there. */
export const ComputerFoldersSchema = z.object({
  path: z.string(),
  parent: z.string().nullable(),
  folders: z.array(z.object({ name: z.string(), path: z.string(), repository: z.boolean() })),
});

/** What happens while a computer is being added over SSH, in this order; steps may be skipped. */
export const ComputerStepSchema = z.enum([
  "connecting",
  "checking",
  "installing",
  "starting",
  "pairing",
]);

/** Messages of `GET /api/computer`, one JSON object per frame. Older versions drop a type they do not know. */
export const ComputerFrameSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("hello"),
    name: z.string(),
    version: z.string(),
    platform: z.string(),
    epoch: z.string(),
    features: z.array(z.string()).default([]),
    /** Addresses its listener answers at now, for other ways to it. */
    addresses: z.array(z.url()).max(16).default([]),
    /** Hardware addresses of its network cards, to wake it. */
    macs: z.array(z.string()).max(8).default([]),
  }),
  z.object({ type: z.literal("addresses"), addresses: z.array(z.url()).max(16) }),
  z.object({ type: z.literal("load"), load: ComputerLoadSchema }),
  z.object({ type: z.literal("models"), models: z.array(z.string()).max(5000) }),
  z.object({ type: z.literal("projects"), projects: z.array(ComputerProjectSchema) }),
  z.object({ type: z.literal("activity"), activity: z.array(ComputerActivitySchema) }),
  z.object({ type: z.literal("ping") }),
  z.object({ type: z.literal("pong") }),
]);

export type ComputerRoute = z.infer<typeof ComputerRouteSchema>;
export type ComputerLoad = z.infer<typeof ComputerLoadSchema>;
export type ComputerErrorCode = z.infer<typeof ComputerErrorCodeSchema>;
export type ComputerStatus = z.infer<typeof ComputerStatusSchema>;
export type Computer = z.infer<typeof ComputerSchema>;
export type ComputersState = z.infer<typeof ComputersStateSchema>;
export type ComputerActivity = z.infer<typeof ComputerActivitySchema>;
export type ComputerProject = z.infer<typeof ComputerProjectSchema>;
export type ComputerProjects = z.infer<typeof ComputerProjectsSchema>;
export type ComputerFolders = z.infer<typeof ComputerFoldersSchema>;
export type ComputerStep = z.infer<typeof ComputerStepSchema>;
export type ComputerFrame = z.infer<typeof ComputerFrameSchema>;

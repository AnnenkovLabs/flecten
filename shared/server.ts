import { z } from "zod";

// Contract of server mode: a headless flectend on a VPS that runs Lines and GitHub around the clock,
// and the link the person's computer opens to it. The desktop, the server and the UI share it.

/** Id of an added computer. It is also the `location` of a workspace whose folder lives there. */
export const ComputerIdSchema = z.string().regex(/^pc_[0-9a-f]{16}$/);

/** Where a project lives. Local projects reach the server only through the link. */
export const ProjectLocationSchema = z.union([z.enum(["local", "server"]), ComputerIdSchema]);

/** A computer linked to the server. The computer dials out; nothing on it is exposed. */
export const ServerComputerSchema = z.object({
  id: z.string().min(1).max(64),
  name: z.string().min(1).max(80),
  online: z.boolean(),
  lastSeenAt: z.string(),
  /** Local project paths the person shared with the server; only these can be reached. */
  projects: z.array(z.object({ path: z.string(), name: z.string() })),
});

/** Why `link.connect` failed, for the UI to translate. The text next to it is only for logs. */
export const LinkErrorCodeSchema = z.enum([
  "bad_address",
  "unreachable",
  "tls",
  "bad_code",
  "version",
  "refused",
]);

/** What the desktop knows about its server. */
export const ServerLinkStateSchema = z.object({
  /** Not connected, connecting, online, or the server refused the link (revoked, wrong code). */
  status: z.enum(["none", "connecting", "online", "offline", "refused"]),
  url: z.string().url().nullable(),
  serverName: z.string().nullable(),
  serverVersion: z.string().nullable(),
  /** Local projects shared with the server. */
  shared: z.array(z.string()),
  error: z.string().nullable(),
});

/** What the server knows about itself, for the desktop and the phone. */
export const ServerStateSchema = z.object({
  name: z.string(),
  version: z.string(),
  url: z.string().url(),
  computers: z.array(ServerComputerSchema),
  /** Repositories cloned on the server, served as server projects. */
  projects: z.array(
    z.object({ path: z.string(), name: z.string(), remote: z.string().nullable() }),
  ),
  /** Providers that have credentials on the server. */
  providers: z.array(z.string()),
  /** Lines state moved from a computer, when it happened. */
  migratedAt: z.string().nullable(),
});

/** Messages on the link WebSocket, both ways, one JSON object per frame. */
export const LinkFrameSchema = z.discriminatedUnion("type", [
  /** Computer to server, first frame. */
  z.object({
    type: z.literal("hello"),
    computerId: z.string(),
    name: z.string(),
    version: z.string(),
    shared: z.array(z.object({ path: z.string(), name: z.string() })),
  }),
  /** Server to computer: run one daemon command in a shared project. */
  z.object({
    type: z.literal("call"),
    id: z.string(),
    project: z.string(),
    command: z.record(z.string(), z.unknown()),
  }),
  /** Computer to server: the answer to a call. */
  z.object({
    type: z.literal("result"),
    id: z.string(),
    ok: z.boolean(),
    value: z.unknown().optional(),
    error: z.string().optional(),
  }),
  /** Computer to server: a relayed message of a session in a shared project, as the daemon relays it. */
  z.object({
    type: z.literal("event"),
    project: z.string(),
    message: z.record(z.string(), z.unknown()),
  }),
  /** Computer to server: the person was active on this computer. */
  z.object({ type: z.literal("activity"), at: z.string(), device: z.literal("desktop") }),
  /** Computer to server: the shared project list changed. */
  z.object({
    type: z.literal("shared"),
    projects: z.array(z.object({ path: z.string(), name: z.string() })),
  }),
  /** Desktop UI to server through the computer: a Lines, Atlas or server command, answered with `result`. */
  z.object({
    type: z.literal("forward"),
    id: z.string(),
    command: z.record(z.string(), z.unknown()),
  }),
  /** Server to computer: a message of the Lines home or a server project, for the desktop UI. */
  z.object({
    type: z.literal("push"),
    workspace: z.string(),
    message: z.record(z.string(), z.unknown()),
  }),
  z.object({ type: z.literal("ping") }),
  z.object({ type: z.literal("pong") }),
]);

/** Daemon commands the server may send over the link. Anything else is refused by the computer. */
export const LINK_CALLS = [
  "run",
  "steer",
  "stop",
  "status",
  "sessions.list",
  "sessions.get",
  "sandboxes.create",
  "sandboxes.list",
  "sandboxes.apply",
  "approval.respond",
  "question.respond",
  "atlas.unfinished",
  "events.replay",
] as const;

export type ProjectLocation = z.infer<typeof ProjectLocationSchema>;
export type LinkErrorCode = z.infer<typeof LinkErrorCodeSchema>;
export type ServerComputer = z.infer<typeof ServerComputerSchema>;
export type ServerLinkState = z.infer<typeof ServerLinkStateSchema>;
export type ServerState = z.infer<typeof ServerStateSchema>;
export type LinkFrame = z.infer<typeof LinkFrameSchema>;

import { z } from "zod";

// Contract of remote control: the daemon's remote listener, the desktop bridge and the browser client share it.

export const REMOTE_DEFAULT_PORT = 4318;
export const REMOTE_PAIRING_TTL_MS = 5 * 60_000;
export const REMOTE_DEVICE_IDLE_MS = 30 * 24 * 60 * 60_000;
export const REMOTE_UPLOAD_MAX_BYTES = 25 * 1024 * 1024;
export const REMOTE_COOKIE = "flecten_device";

export const RemoteRouteKindSchema = z.enum([
  "lan",
  "tailscale",
  "cloudflare-quick",
  "cloudflare-named",
]);
export const RemoteRouteStatusSchema = z.enum(["off", "starting", "on", "unavailable", "error"]);
export const RemoteRouteDetailSchema = z.enum([
  "not_installed",
  "not_logged_in",
  "port_in_use",
  "token_missing",
  "token_invalid",
  "exited",
  "downloading",
  "download_failed",
]);

export const RemoteRouteSchema = z.object({
  kind: RemoteRouteKindSchema,
  status: RemoteRouteStatusSchema,
  url: z.string().url().optional(),
  detail: RemoteRouteDetailSchema.optional(),
});

export const RemoteDeviceSchema = z.object({
  id: z.string().min(1).max(64),
  label: z.string().min(1).max(80),
  createdAt: z.string(),
  lastSeenAt: z.string(),
  online: z.boolean(),
  push: z.boolean(),
  /** A computer linked to a Flecten server, as opposed to a phone or a browser. */
  kind: z.enum(["phone", "browser", "computer"]),
  current: z.boolean().optional(),
});

export const RemoteStateSchema = z.object({
  enabled: z.boolean(),
  port: z.number().int().min(1).max(65535),
  lan: z.boolean(),
  keepAwake: z.boolean(),
  background: z.boolean(),
  routes: z.array(RemoteRouteSchema),
  devices: z.array(RemoteDeviceSchema),
});

export const RemoteSettingsPatchSchema = z
  .object({
    enabled: z.boolean(),
    lan: z.boolean(),
    keepAwake: z.boolean(),
    background: z.boolean(),
    tailscale: z.boolean(),
    cloudflare: z.object({
      mode: z.enum(["off", "quick", "named"]),
      token: z.string().min(1).max(4096).optional(),
      hostname: z.string().min(1).max(253).optional(),
    }),
  })
  .partial()
  .strict();

export const RemotePairingSchema = z.object({
  code: z.string().length(12),
  expiresAt: z.string(),
  links: z.array(z.object({ route: RemoteRouteKindSchema, url: z.string().url() })),
});

export const RemoteSessionSchema = z.object({
  device: RemoteDeviceSchema,
  daemon: z.object({ version: z.string(), protocolVersion: z.number().int(), epoch: z.string() }),
  vapidPublicKey: z.string().nullable(),
});

export const RemoteProjectSchema = z.object({
  path: z.string(),
  name: z.string(),
  projectless: z.boolean(),
});

export const RemotePushKindSchema = z.enum([
  "approval",
  "question",
  "done",
  "failed",
  "message",
  "notify",
]);

export const RemotePushPayloadSchema = z.object({
  kind: RemotePushKindSchema,
  text: z.string().max(200).optional(),
  chat: z.string().max(120),
  project: z.string().max(120),
  url: z.string(),
  /** Set when the notification may answer this approval itself; absent when only the chat may. */
  approval: z.string().max(128).optional(),
});

/** What the actions of an approval notification post to `/api/answer`. */
export const RemoteAnswerSchema = z.strictObject({
  /** The added computer the chat is on; absent for this one. */
  computer: z.string().max(64).optional(),
  project: z.string().min(1).max(4096),
  sessionId: z.string().min(1).max(128),
  approvalId: z.string().min(1).max(128),
  allow: z.boolean(),
});

export const RemotePushSubscriptionSchema = z.object({
  endpoint: z.string().url(),
  keys: z.object({ p256dh: z.string().min(1), auth: z.string().min(1) }),
});

// A frame the browser sends on a workspace socket next to `{"command":...}`; the daemon consumes it.
export const RemoteVisibilityFrameSchema = z.object({ remote: z.object({ visible: z.boolean() }) });

export type RemoteRouteKind = z.infer<typeof RemoteRouteKindSchema>;
export type RemoteRoute = z.infer<typeof RemoteRouteSchema>;
export type RemoteDevice = z.infer<typeof RemoteDeviceSchema>;
export type RemoteState = z.infer<typeof RemoteStateSchema>;
export type RemoteSettingsPatch = z.infer<typeof RemoteSettingsPatchSchema>;
export type RemotePairing = z.infer<typeof RemotePairingSchema>;
export type RemoteSession = z.infer<typeof RemoteSessionSchema>;
export type RemoteProject = z.infer<typeof RemoteProjectSchema>;
export type RemotePushKind = z.infer<typeof RemotePushKindSchema>;
export type RemotePushPayload = z.infer<typeof RemotePushPayloadSchema>;
export type RemoteAnswer = z.infer<typeof RemoteAnswerSchema>;
export type RemotePushSubscription = z.infer<typeof RemotePushSubscriptionSchema>;

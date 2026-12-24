import { z } from "zod";

/** Contract between the runtime and the window for MCP servers. Texts for people are made in the window. */

const Name = z.string().min(1).max(256);
const Text = z.string().max(8192);

/** Why a server does not work, decided from typed errors. `detail` is the original message. */
export const McpProblemSchema = z.object({
  kind: z.enum([
    /** The server answered 401 and signs people in through a browser. */
    "sign_in",
    /** The server answered 401 or 403 to a key that was sent. */
    "key_rejected",
    /** The sign-in service does not register apps by itself: a client id is needed. */
    "client_id",
    /** The program that starts the server is not installed. */
    "runtime_missing",
    /** The address answers, but not as an MCP server. */
    "not_mcp",
    "unreachable",
    "timeout",
    /** The process ended before or during the connection. */
    "exited",
    "invalid_config",
    "other",
  ]),
  detail: z.string(),
  /** The program that is missing, for `runtime_missing`. */
  command: z.string().optional(),
  status: z.number().int().optional(),
});
export type McpProblem = z.infer<typeof McpProblemSchema>;

export const MCP_ACCESS = ["default", "allow", "ask", "off"] as const;
export const McpAccessSchema = z.enum(MCP_ACCESS);
/** `default` follows the MCP permission of the access mode, `off` hides the tool from the agent. */
export type McpAccess = z.infer<typeof McpAccessSchema>;

export const McpToolViewSchema = z.object({
  /** Name the model calls, `mcp_<server>_<tool>`. */
  id: z.string(),
  /** Name inside the server. */
  name: z.string(),
  title: z.string(),
  description: z.string(),
  /** What the server claims about the tool. Shown as a claim and never used to allow a call. */
  readOnly: z.boolean().optional(),
  destructive: z.boolean().optional(),
  icon: z.string().optional(),
  /** `ui://` address of the widget that shows results of this tool. */
  app: z.string().optional(),
  /** Callable only by the server's own widgets, never by the model. */
  appOnly: z.boolean().optional(),
  /** In the current access mode a call runs without a question, unless `access` says otherwise. */
  free: z.boolean().optional(),
  access: McpAccessSchema,
});
export type McpToolView = z.infer<typeof McpToolViewSchema>;

export const McpServerViewSchema = z.object({
  id: z.string(),
  /** Name the person gave, else the title the server reports, else the id. */
  name: z.string(),
  /** `data:` picture, downloaded and size-checked by the runtime. */
  icon: z.string().optional(),
  website: z.string().optional(),
  description: z.string().optional(),
  kind: z.enum(["local", "remote"]),
  /** Exact address or command line, without secret values. */
  target: z.string(),
  enabled: z.boolean(),
  /** Set for a server that a module brings: it is managed with the module. */
  module: z.string().optional(),
  state: z.enum(["connecting", "ready", "degraded", "closed", "failed"]),
  problem: McpProblemSchema.optional(),
  /** The person signed in through the browser. */
  signedIn: z.boolean().optional(),
  readOnly: z.boolean().optional(),
  protocol: z.string().optional(),
  tools: z.array(McpToolViewSchema),
});
export type McpServerView = z.infer<typeof McpServerViewSchema>;

/** A value the person gives before a server can start. `key` stands as `${key}` in the draft's server. */
export const McpFieldSchema = z.object({
  key: Name,
  label: z.string().min(1).max(256),
  description: z.string().max(2000).optional(),
  required: z.boolean(),
  secret: z.boolean(),
  format: z.enum(["string", "number", "boolean", "file", "folder"]).default("string"),
  value: Text.optional(),
  placeholder: Text.optional(),
  choices: z.array(Text).max(200).optional(),
});
export type McpField = z.infer<typeof McpFieldSchema>;

export const McpDraftServerSchema = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("remote"),
    url: z.string().min(1).max(8192),
    headers: z.record(Name, Text).default({}),
  }),
  z.object({
    kind: z.literal("local"),
    command: z.string().min(1).max(2048),
    args: z.array(Text).max(128).default([]),
    env: z.record(Name, Text).default({}),
    cwd: z.string().max(2048).optional(),
  }),
]);
export type McpDraftServer = z.infer<typeof McpDraftServerSchema>;

/** A server that is recognized but not added yet. */
export const McpDraftSchema = z.object({
  id: Name,
  name: z.string().min(1).max(256),
  description: z.string().max(2000).optional(),
  website: z.string().max(2048).optional(),
  /** Publisher name in the registry, or the domain of the address. */
  publisher: z.string().max(256).optional(),
  /** Where the picture comes from: an `https:` address or a file of an unpacked extension. */
  iconSource: z.string().max(2048).optional(),
  /** The same picture as `data:`, loaded and size-checked by the runtime. */
  icon: z.string().optional(),
  server: McpDraftServerSchema,
  fields: z.array(McpFieldSchema).max(64).default([]),
  /** The program of a local server is not installed here. */
  missing: z.string().optional(),
  /** Id of a saved server with the same address or command. */
  added: z.string().optional(),
});
export type McpDraft = z.infer<typeof McpDraftSchema>;

export const McpCatalogSchema = z.object({
  entries: z.array(McpDraftSchema),
  /** False when the public registry did not answer; the built-in list is still there. */
  registry: z.boolean(),
});
export type McpCatalog = z.infer<typeof McpCatalogSchema>;

export const MCP_APPS = [
  "claude-code",
  "claude-desktop",
  "codex",
  "cursor",
  "vscode",
  "windsurf",
  "gemini",
  "zed",
] as const;
/** Servers saved in other programs on this computer. Secret values never leave the runtime. */
export const McpFoundSchema = z.array(
  z.object({
    app: z.enum(MCP_APPS),
    servers: z.array(
      z.object({
        id: Name,
        kind: z.enum(["local", "remote"]),
        target: z.string(),
        added: z.boolean(),
      }),
    ),
  }),
);
export type McpFound = z.infer<typeof McpFoundSchema>;

export const McpEditSchema = z
  .object({
    name: z.string().trim().max(256),
    enabled: z.boolean(),
    readOnly: z.boolean(),
    url: z.string().max(8192),
    command: z.string().max(2048),
    args: z.array(Text).max(128),
    cwd: z.string().max(2048),
    timeoutMs: z.number().int().min(1000).max(300_000),
    clientId: z.string().trim().max(512),
    /** Kept with the other keys, never in the settings file. `null` removes it. */
    clientSecret: z.string().trim().min(1).max(8192).nullable(),
    /** Headers or environment variables. `null` removes one, a missing name stays as it is. */
    values: z.record(Name, Text.nullable()),
  })
  .partial()
  .strict();
export type McpEdit = z.infer<typeof McpEditSchema>;

/** Names of saved headers or variables; the values stay in the runtime. */
export const McpServerDetailSchema = z.object({
  id: z.string(),
  url: z.string().optional(),
  command: z.string().optional(),
  args: z.array(z.string()).optional(),
  cwd: z.string().optional(),
  clientId: z.string().optional(),
  /** A client secret is saved. */
  clientSecret: z.boolean().optional(),
  /** Remote servers: the address to allow in the service's own app settings. */
  redirect: z.string().optional(),
  timeoutMs: z.number(),
  values: z.array(z.string()),
});
export type McpServerDetail = z.infer<typeof McpServerDetailSchema>;

const Domains = z.array(z.string().max(512)).max(100).optional().catch(undefined);
export const McpAppMetaSchema = z.object({
  csp: z
    .object({
      connectDomains: Domains,
      resourceDomains: Domains,
      frameDomains: Domains,
      baseUriDomains: Domains,
    })
    .optional()
    .catch(undefined),
  permissions: z
    .object({
      camera: z.object({}).optional(),
      microphone: z.object({}).optional(),
      geolocation: z.object({}).optional(),
      clipboardWrite: z.object({}).optional(),
    })
    .optional()
    .catch(undefined),
  prefersBorder: z.boolean().optional().catch(undefined),
});
export type McpAppMeta = z.infer<typeof McpAppMetaSchema>;

export const MCP_APP_MIME = "text/html;profile=mcp-app";
export const MAX_MCP_APP_HTML = 8 * 1024 * 1024;

export const McpAppSchema = McpAppMetaSchema.extend({
  html: z.string().max(MAX_MCP_APP_HTML),
  /** The server is not connected, so this is the copy kept from the last time. */
  saved: z.boolean(),
});
export type McpApp = z.infer<typeof McpAppSchema>;

/** `data` of a finished MCP tool call: what the window needs to name it and to draw its widget. */
export const McpResultDataSchema = z.object({
  kind: z.literal("mcp"),
  server: z.string(),
  serverName: z.string().optional(),
  tool: z.string(),
  title: z.string().optional(),
  structuredContent: z.unknown().optional(),
  app: z
    .object({
      uri: z.string(),
      /** The original `CallToolResult`; absent when it is too large to keep. */
      result: z.record(z.string(), z.unknown()).optional(),
    })
    .optional(),
});
export type McpResultData = z.infer<typeof McpResultDataSchema>;

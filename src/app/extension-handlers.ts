import { z } from "zod";
import { MCP_APPS, McpAccessSchema, McpDraftSchema, McpEditSchema } from "../../shared/mcp";
import { McpElicitationResponseSchema } from "../mcp/elicitation";
import { mcpService } from "./mcp-service";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const EXTENSION_COMMANDS = [
  "mcp.status",
  "mcp.detect",
  "mcp.search",
  "mcp.found",
  "mcp.import",
  "mcp.add",
  "mcp.edit",
  "mcp.detail",
  "mcp.remove",
  "mcp.access",
  "mcp.reconnect",
  "mcp.oauth.start",
  "mcp.oauth.cancel",
  "mcp.oauth.signout",
  "mcp.app.open",
  "mcp.app.call",
  "mcp.app.read",
  "mcp.app.context",
  "mcp.elicitation.respond",
  "mcp.resource",
  "mcp.prompt",
  "skills.list",
  "skills.resource",
  "skills.reload",
  "skills.cards",
  "skills.cards.write",
  "skills.cards.cancel",
] as const;
export type ExtensionCommandType = (typeof EXTENSION_COMMANDS)[number];

const Id = z.string().min(1).max(256);
const Args = z.record(z.string().min(1).max(128), z.string().max(8192));
const Values = z.record(z.string().min(1).max(256), z.string().max(8192));

const Uri = z.string().min(1).max(4096);
const DetectSchema = z.union([
  z.object({ path: z.string().min(1).max(4096) }),
  z.object({ text: z.string().max(200_000) }),
]);

export function extensionHandlers(app: AppService): Record<ExtensionCommandType, Handler> {
  const mcp = () => mcpService({ ...app.extensions.host, extensions: app.extensions });
  return {
    "mcp.status": async () => ({ mcp: await mcp().status() }),
    "mcp.detect": async (command) => ({
      mcpDrafts: await mcp().detect(DetectSchema.parse(command)),
    }),
    "mcp.search": async (command) => ({
      mcpCatalog: await mcp().search(z.string().max(256).parse(command.query)),
    }),
    "mcp.found": async () => ({ mcpFound: await mcp().found() }),
    "mcp.import": async (command) => {
      const service = mcp();
      const { ids, drafts } = await service.import(
        z.enum(MCP_APPS).parse(command.app),
        z.array(Id).max(64).parse(command.ids),
      );
      return { mcp: await service.status(), ids, mcpDrafts: drafts };
    },
    "mcp.add": async (command) => {
      const service = mcp();
      const id = await service.add(
        McpDraftSchema.parse(command.draft),
        Values.parse(command.values ?? {}),
      );
      return { mcp: await service.status(), id };
    },
    "mcp.edit": async (command) => ({
      mcp: await mcp().edit(Id.parse(command.id), McpEditSchema.parse(command.edit)),
    }),
    "mcp.detail": (command) => ({ mcpDetail: mcp().detail(Id.parse(command.id)) }),
    "mcp.remove": async (command) => ({ mcp: await mcp().remove(Id.parse(command.id)) }),
    "mcp.access": async (command) => ({
      mcp: await mcp().access(
        Id.parse(command.id),
        z.array(Id).min(1).max(2000).parse(command.tools),
        McpAccessSchema.parse(command.access),
      ),
    }),
    "mcp.reconnect": async (command) => ({
      mcp: await mcp().reconnect(Id.optional().parse(command.id)),
    }),
    "mcp.oauth.start": async (command) => ({
      authorization: await mcp().startSignIn(Id.parse(command.id)),
    }),
    "mcp.oauth.cancel": (command) => {
      mcp().cancelSignIn(Id.parse(command.id));
      return {};
    },
    "mcp.oauth.signout": async (command) => ({ mcp: await mcp().signOut(Id.parse(command.id)) }),
    "mcp.app.open": async (command) => ({
      mcpApp: await mcp().app.open(Id.parse(command.server), Uri.parse(command.uri)),
    }),
    "mcp.app.call": async (command) => ({
      mcpResult: await mcp().app.call(
        Id.parse(command.server),
        Id.parse(command.tool),
        command.args ?? {},
      ),
    }),
    "mcp.app.read": async (command) => ({
      mcpResource: await mcp().app.read(Id.parse(command.server), Uri.parse(command.uri)),
    }),
    "mcp.app.context": (command) => {
      mcp().app.context(
        Id.parse(command.sessionId),
        Id.parse(command.callId),
        Id.parse(command.server),
        z.string().max(200_000).parse(command.text),
      );
      return {};
    },
    "mcp.elicitation.respond": (command) => ({
      answered: app.extensions.answer(
        Id.parse(command.id),
        McpElicitationResponseSchema.parse(command.response),
      ),
    }),
    "mcp.resource": async (command) => ({
      attachedContext: await app.extensions.resource(
        Id.parse(command.server),
        z.string().min(1).max(4096).parse(command.uri),
      ),
    }),
    "mcp.prompt": async (command) => ({
      attachedContext: await app.extensions.prompt(
        Id.parse(command.server),
        Id.parse(command.name),
        Args.optional().parse(command.args),
      ),
    }),
    "skills.resource": async (command) => ({
      resource: await app.extensions.skillResource(
        Id.parse(command.name),
        z.string().min(1).max(4096).parse(command.path),
      ),
    }),
    "skills.list": async () => ({ skills: await app.extensions.skills() }),
    "skills.reload": async () => ({ skills: await app.reloadSkills() }),
    "skills.cards": async () => ({ skillCards: await app.skillCards.snapshot() }),
    "skills.cards.write": async (command) => ({
      skillCards: await app.skillCards.write(
        command.model,
        z.boolean().optional().parse(command.all) ?? false,
      ),
    }),
    "skills.cards.cancel": async () => ({ skillCards: await app.skillCards.cancel() }),
  };
}

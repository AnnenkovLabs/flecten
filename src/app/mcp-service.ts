import { extname, isAbsolute, join } from "node:path";
import type {
  MCP_APPS,
  McpAccess,
  McpDraft,
  McpEdit,
  McpFound,
  McpServerDetail,
} from "../../shared/mcp";
import { mcpSecretName } from "../config/mcp-secrets";
import {
  type HarnessConfig,
  McpServerConfigSchema,
  PermissionsConfigSchema,
} from "../config/schema";
import { removeAppCopies } from "../mcp/app-copies";
import { parseSessionConfig } from "../mcp/connection";
import { openBundle } from "../mcp/setup/bundle";
import { detectMcp } from "../mcp/setup/detect";
import { draftId, fillDraft, sameServer } from "../mcp/setup/draft";
import { foundServers } from "../mcp/setup/found";
import { mcpCatalog } from "../mcp/setup/popular";
import { mcpToolName } from "../mcp/tools";
import { isToolRule, mcpTarget } from "../mcp/view";
import type { ExtensionRuntime } from "./extension-runtime";
import { changesSignInApp, editServer, serverDetail } from "./mcp-edit";
import { mcpDataFolder, mcpWidgets } from "./mcp-widgets";

type App = (typeof MCP_APPS)[number];
type Server = HarnessConfig["mcp"]["servers"][string];

export interface McpServiceDeps {
  cwd: string;
  config(): HarnessConfig;
  commit(next: () => HarnessConfig, clearSecrets?: string[]): Promise<void>;
  drafts: Map<string, McpDraft>;
  extensions: ExtensionRuntime;
}

/** Every value of an imported server is treated as a key: it was one somewhere else. */
function imported(server: Server): Server {
  const names = Object.keys("url" in server ? server.headers : server.env);
  return names.length
    ? { ...server, secrets: [...new Set([...(server.secrets ?? []), ...names])] }
    : server;
}

const complete = (draft: McpDraft) => draft.fields.every((field) => !field.required || field.value);

function withoutSecrets(draft: McpDraft): McpDraft {
  return {
    ...draft,
    fields: draft.fields.map((field) => {
      if (!field.secret) return field;
      const { value: _secret, ...rest } = field;
      return rest;
    }),
  };
}

/** One function per command of the window. Every write goes through `commit`. */
export function mcpService({ cwd, config, commit, drafts, extensions }: McpServiceDeps) {
  const saved = (id: string): Server => {
    const server = config().mcp.servers[id];
    if (!server) throw new Error(`Unknown MCP server "${id}"`);
    return server;
  };
  const addedAs = (draft: McpDraft) =>
    Object.entries(config().mcp.servers).find(([, server]) =>
      sameServer(draft, parseSessionConfig(server)),
    )?.[0];
  const mark = (draft: McpDraft): McpDraft => {
    const added = addedAs(draft);
    return added ? { ...draft, added } : draft;
  };
  const status = async () => {
    await extensions.signIns();
    return extensions.status();
  };
  /** Saves new servers under free ids and returns the ids. */
  const save = async (servers: Array<{ id: string; server: Server }>): Promise<string[]> => {
    const ids: string[] = [];
    if (!servers.length) return ids;
    await commit(() => {
      const next = structuredClone(config());
      for (const { id, server } of servers) {
        const free = draftId(id, Object.keys(next.mcp.servers));
        next.mcp.servers[free] = server;
        ids.push(free);
      }
      return next;
    });
    return ids;
  };

  return {
    status,
    async search(query: string) {
      const catalog = await mcpCatalog(query, {});
      return { ...catalog, entries: catalog.entries.map(mark) };
    },
    async detect(source: { text: string } | { path: string }): Promise<McpDraft[]> {
      if ("text" in source) return (await detectMcp(source.text)).map(mark);
      const { path } = source;
      if (!isAbsolute(path) || ![".mcpb", ".dxt"].includes(extname(path).toLowerCase()))
        throw new Error("Choose an .mcpb or .dxt file.");
      return [mark(await openBundle(path, join(mcpDataFolder(cwd), "mcp-bundles")))];
    },
    async found(): Promise<McpFound> {
      return (await foundServers(cwd)).map(({ app, servers }) => ({
        app,
        servers: servers.map((draft) => ({
          id: draft.id,
          kind: draft.server.kind,
          target: mcpTarget(draft.server),
          added: addedAs(draft) !== undefined,
        })),
      }));
    },
    async import(app: App, chosen: string[]) {
      extensions.requireTrust();
      const listed = (await foundServers(cwd)).find((entry) => entry.app === app)?.servers ?? [];
      const picked = listed.filter(
        (draft) => chosen.includes(draft.id) && addedAs(draft) === undefined,
      );
      const waiting = picked.filter((draft) => !complete(draft));
      for (const draft of waiting) drafts.set(draft.id, draft);
      const ids = await save(
        picked.filter(complete).map((draft) => ({
          id: draft.id,
          server: imported(McpServerConfigSchema.parse(fillDraft(draft, {}))),
        })),
      );
      return { ids, drafts: waiting.map(withoutSecrets) };
    },
    async add(draft: McpDraft, values: Record<string, string>): Promise<string> {
      extensions.requireTrust();
      // Values kept from an import fill in only for exactly the server they were read with.
      const found = drafts.get(draft.id);
      const kept =
        found && JSON.stringify(found.server) === JSON.stringify(draft.server) ? found : undefined;
      const filled = kept
        ? {
            ...Object.fromEntries(
              kept.fields.flatMap((field) => (field.value ? [[field.key, field.value]] : [])),
            ),
            ...Object.fromEntries(Object.entries(values).filter(([, value]) => value)),
          }
        : values;
      const server = McpServerConfigSchema.parse(fillDraft(draft, filled));
      const [id = ""] = await save([{ id: draft.id, server: kept ? imported(server) : server }]);
      if (kept) drafts.delete(draft.id);
      return id;
    },
    async edit(id: string, edit: McpEdit) {
      extensions.requireTrust();
      const before = saved(id);
      editServer(before, edit);
      // Tokens and the registration belong to the old app.
      if (changesSignInApp(before, edit)) await extensions.forgetSignIn(id);
      const clear: string[] = [];
      await commit(() => {
        const next = structuredClone(config());
        const server = editServer(saved(id), edit);
        next.mcp.servers[id] = server;
        const keeps = server.secrets?.length || ("url" in server && server.oauth?.clientSecret);
        if (!keeps) clear.push(mcpSecretName(id));
        return next;
      }, clear);
      return status();
    },
    detail: (id: string): McpServerDetail => serverDetail(id, saved(id)),
    async remove(id: string) {
      saved(id);
      const tools = new Set(
        extensions
          .status()
          .servers.find((server) => server.id === id)
          ?.tools.map((tool) => tool.id),
      );
      // A tool name is `mcp_<server>_<tool>`; the longest server prefix owns it.
      const prefix = mcpToolName(id, "");
      const longer = Object.keys(config().mcp.servers)
        .map((other) => mcpToolName(other, ""))
        .filter((other) => other.length > prefix.length);
      const owned = (tool: string) =>
        tools.has(tool) ||
        (tool.startsWith(prefix) && !longer.some((other) => tool.startsWith(other)));
      await extensions.forgetSignIn(id);
      await commit(() => {
        const next = structuredClone(config());
        delete next.mcp.servers[id];
        if (next.permissions)
          next.permissions.rules = next.permissions.rules.filter(
            (rule) => !(rule.action === "mcp" && rule.tool && owned(rule.tool)),
          );
        return next;
      }, [mcpSecretName(id)]);
      await removeAppCopies(mcpDataFolder(cwd), id);
      return status();
    },
    async access(id: string, tools: string[], access: McpAccess) {
      saved(id);
      const view = extensions.status().servers.find((server) => server.id === id);
      const called = tools.map(
        (name) => view?.tools.find((tool) => tool.name === name)?.id ?? mcpToolName(id, name),
      );
      await commit(() => {
        const next = structuredClone(config());
        const server = next.mcp.servers[id];
        if (!server) throw new Error(`Unknown MCP server "${id}"`);
        const off = new Set(server.offTools);
        for (const tool of tools) {
          if (access === "off") off.add(tool);
          else off.delete(tool);
        }
        if (off.size) server.offTools = [...off];
        else delete server.offTools;
        if (server.allowTools?.length) {
          const rest = server.allowTools.filter((tool) => !tools.includes(tool));
          // An emptied list would allow every tool.
          if (access !== "off") server.allowTools = [...rest, ...tools];
          else if (rest.length) server.allowTools = rest;
        }
        if (access === "off") return next;
        const section = next.permissions ?? PermissionsConfigSchema.parse({});
        section.rules = section.rules.filter(
          (rule) => !called.some((tool) => isToolRule(rule, tool)),
        );
        if (access !== "default")
          section.rules.push(
            ...called.map((tool) => ({ action: "mcp" as const, tool, policy: access })),
          );
        next.permissions = section;
        return next;
      });
      return status();
    },
    async reconnect(id?: string) {
      await extensions.reconnect(id);
      return status();
    },
    async startSignIn(id: string) {
      await extensions.signIns();
      return extensions.authorize(id);
    },
    cancelSignIn: (id: string) => extensions.cancelAuthorization(id),
    async signOut(id: string) {
      await extensions.signOut(id);
      return status();
    },
    app: mcpWidgets({ cwd, config, extensions }),
  };
}

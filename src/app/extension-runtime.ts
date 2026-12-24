import type { McpDraft, McpProblem } from "../../shared/mcp";
import type { HarnessConfig } from "../config/schema";
import type { McpHttpServerConfig } from "../mcp/config";
import { isHttpServerConfig } from "../mcp/config";
import { type McpConnection, parseSessionConfig } from "../mcp/connection";
import { McpElicitationBroker } from "../mcp/elicitation";
import { McpOAuthClient } from "../mcp/oauth-client";
import type { McpSessionRuntime } from "../mcp/session";
import { mcpServerViews } from "../mcp/view";
import { PermissionEngine } from "../security/permissions";
import { readSkillResource } from "../skills/resource";
import { listSkillResourcesFor } from "../skills/resources";
import type { AppExtensions } from "./extensions";
import { McpAppContexts } from "./mcp-app-context";
import { mcpSecretStore } from "./mcp-oauth";
import { permissionRules } from "./service-policy";

/** How long a run waits for servers that are still connecting. Nobody sends a second message headless. */
const RUN_WAIT_MS = 3000;
const HEADLESS_WAIT_MS = 15_000;
const REFRESH_MS = 200;

type Commit = (next: () => HarnessConfig, clearSecrets?: string[]) => Promise<void>;

export function extensionRuntime(
  cwd: string,
  current: () => AppExtensions,
  refresh: () => Promise<void>,
  config: () => HarnessConfig,
) {
  const elicitation = new McpElicitationBroker();
  const authorizations = new Map<string, McpOAuthClient>();
  const configurations = new Map<string, string>();
  /** Providers whose saved sign-in was looked up once. */
  const looked = new WeakSet<McpOAuthClient>();
  /** Module servers, with the name of the module that brings them. */
  const moduleRuntimes = new Map<McpSessionRuntime, string>();
  const contexts = new McpAppContexts();
  const headless = process.env.FLECTEN_CLI_HEADLESS === "1";
  let commit: Commit | undefined;
  let changedEarly = false;
  let closed = false;
  let pendingRefresh: ReturnType<typeof setTimeout> | undefined;

  const live = (): McpSessionRuntime | undefined => {
    const mcp = current().mcp;
    return "reconnect" in mcp ? (mcp as McpSessionRuntime) : undefined;
  };
  const runtime = (): McpSessionRuntime => {
    const mcp = live();
    if (!mcp) throw new Error("Trust this project folder first.");
    return mcp;
  };
  const sessions = () => [live(), ...moduleRuntimes.keys()].filter((entry) => entry !== undefined);
  const owners = (id: string) =>
    [...moduleRuntimes.keys()].filter((module) =>
      module.statuses.some((status) => status.id === id),
    );

  /** Servers that changed on their own reach the tools and the prompt in one refresh. */
  const changed = () => {
    if (!commit) changedEarly = true;
    else if (!pendingRefresh && !closed) {
      pendingRefresh = setTimeout(() => {
        pendingRefresh = undefined;
        // The next run refreshes again and reports what is wrong.
        refresh().catch(() => undefined);
      }, REFRESH_MS);
      pendingRefresh.unref?.();
    }
  };

  /** A tool call that waited for this sign-in goes on. */
  const answerSignIns = (id: string) => {
    if (!sessions().some((mcp) => mcp.statuses.some((s) => s.id === id && s.state === "ready")))
      return;
    for (const request of elicitation.pending())
      if (request.server === id && request.mode === "sign_in")
        elicitation.answer(request.id, { action: "accept" });
  };
  const reconnect = async (id?: string) => {
    const targets = id ? owners(id) : [];
    if (targets.length) await Promise.all(targets.map((module) => module.reconnect(id)));
    else await runtime().reconnect(id);
    if (id) answerSignIns(id);
    await refresh();
    return view();
  };
  /** A sign-in that changed reconnects the server, unless it is turned off. */
  const signInChanged = async (id: string) => {
    if (owners(id).length || live()?.statuses.some((status) => status.id === id))
      await reconnect(id);
  };
  /** Every remote server without a key of its own can be signed in to. */
  function oauth(id: string, server: McpHttpServerConfig) {
    if (Object.keys(server.headers).some((name) => name.toLowerCase() === "authorization")) {
      authorizations.get(id)?.cancel();
      authorizations.delete(id);
      return undefined;
    }
    let provider = authorizations.get(id);
    const signature = JSON.stringify([server.url, server.headers, server.oauth]);
    if (!provider || configurations.get(id) !== signature) {
      provider?.cancel();
      const store = mcpSecretStore(cwd, id, server.url);
      provider = new McpOAuthClient(id, server, store, () => signInChanged(id));
      authorizations.set(id, provider);
      configurations.set(id, signature);
    }
    return provider;
  }
  /** The sign-in of a saved server, connected or not. */
  function savedSignIn(id: string) {
    const saved = config().mcp.servers[id];
    if (!saved) return authorizations.get(id);
    try {
      const server = parseSessionConfig(saved);
      return isHttpServerConfig(server) ? oauth(id, server) : undefined;
    } catch {
      return undefined;
    }
  }
  function view() {
    const mcp = live();
    const permissions = new PermissionEngine({ rules: permissionRules(config()) });
    return {
      servers: mcpServerViews({
        servers: config().mcp.servers,
        runtime: mcp,
        modules: moduleRuntimes,
        rules: config().permissions?.rules,
        free: (tool) =>
          permissions.check({ action: "mcp", tool, cwd, safety: "unbounded" }).policy === "allow",
        authorization: (id) => authorizations.get(id),
      }),
      logs: mcp?.logs(undefined, 100) ?? [],
      catalogs: (current().mcp.catalogs ?? []).map(({ server, resourceItems, promptItems }) => ({
        server,
        resources: resourceItems,
        prompts: promptItems,
      })),
      elicitation: elicitation.pending(),
      authorizations: [...authorizations.values()].flatMap((provider) => {
        const status = provider.status();
        return status ? [status] : [];
      }),
    };
  }
  /** Servers the model cannot use because of a problem. */
  const trouble = () => {
    const off: Record<string, McpProblem["kind"]> = {};
    for (const mcp of sessions())
      for (const { id, state, problem } of mcp.statuses)
        if (problem && state !== "ready" && state !== "closed") off[id] = problem.kind;
    return off;
  };

  return {
    options: {
      elicitation,
      tokenProviderFor: oauth,
      wait: false,
      onChange: changed,
      interactive: !headless && process.env.FLECTEN_LINES !== "1",
    },
    sessionOptions: {
      takeAppContexts: (sessionId: string) => contexts.take(sessionId),
      connectorTrouble: trouble,
    },
    contexts,
    /** What the MCP commands need to save; `listen` supplies the writer. */
    host: {
      cwd,
      config,
      commit: ((next, clearSecrets) => {
        if (!commit) throw new Error("The app is still starting.");
        return commit(next, clearSecrets);
      }) as Commit,
      /** Found servers that wait for a value before they can be added. */
      drafts: new Map<string, McpDraft>(),
    },
    /** Called once the service is built: from now on server changes refresh it. */
    listen(write: Commit) {
      commit = write;
      if (changedEarly) changed();
    },
    async settled() {
      const mcp = live();
      if (!mcp) return;
      let timer: ReturnType<typeof setTimeout> | undefined;
      await Promise.race([
        mcp.settled(),
        new Promise<void>((done) => {
          timer = setTimeout(done, headless ? HEADLESS_WAIT_MS : RUN_WAIT_MS);
        }),
      ]);
      clearTimeout(timer);
    },
    registerRuntime(module: McpSessionRuntime, name: string) {
      moduleRuntimes.set(module, name);
      return () => {
        moduleRuntimes.delete(module);
      };
    },
    requireTrust: () => {
      runtime();
    },
    connection(id: string): McpConnection | undefined {
      return sessions()
        .flatMap((mcp) => mcp.connections())
        .find((connection) => connection.id === id);
    },
    status: view,
    /** Looks up saved sign-ins once, so servers that are off show them too. */
    async signIns() {
      await Promise.all(
        Object.keys(config().mcp.servers).map(async (id) => {
          const provider = savedSignIn(id);
          if (!provider || looked.has(provider)) return;
          looked.add(provider);
          // An unreadable store leaves the server shown as not signed in.
          await provider.tokens().catch(() => undefined);
        }),
      );
    },
    reconnect,
    /** A running session reconnects only the servers that changed; false when there is none. */
    async apply() {
      const mcp = live();
      if (!mcp) return false;
      const servers = config().mcp.servers;
      for (const [id, provider] of authorizations)
        if (!owners(id).length && servers[id]?.enabled !== true) provider.cancel();
      await mcp.apply(servers, { wait: false });
      return true;
    },
    async authorize(id: string) {
      const provider = authorizations.get(id);
      if (!provider) throw new Error("Save the OAuth HTTP server before signing in.");
      return provider.start();
    },
    cancelAuthorization(id: string) {
      authorizations.get(id)?.cancel();
    },
    async signOut(id: string) {
      const provider = savedSignIn(id);
      if (!provider) throw new Error("This server has no sign-in.");
      await provider.signOut();
      return view();
    },
    /** Deletes a saved sign-in without connecting again, for a server that changes or goes. */
    async forgetSignIn(id: string) {
      authorizations.get(id)?.cancel();
      authorizations.delete(id);
      const saved = config().mcp.servers[id];
      if (!saved || !("url" in saved)) return;
      const server = parseSessionConfig(saved) as McpHttpServerConfig;
      const store = mcpSecretStore(cwd, id, server.url);
      // Also for a server that now sends a key and still has an older sign-in saved.
      await new McpOAuthClient(id, server, store, async () => undefined).forget();
    },
    answer: (id: string, response: unknown) => elicitation.answer(id, response),
    resource: (server: string, uri: string) => runtime().attachResource(server, uri),
    prompt: (server: string, name: string, args?: Record<string, string>) =>
      runtime().invokePrompt(server, name, args),
    async skillResource(name: string, path: string) {
      const skill = current().skills.skills.find((entry) => entry.name === name);
      if (!skill) throw new Error("Skill not found.");
      return readSkillResource(skill, path);
    },
    async skills() {
      return Promise.all(
        current().skills.skills.map(async (skill) => ({
          ...skill,
          resources: await listSkillResourcesFor(skill),
        })),
      );
    },
    close() {
      closed = true;
      clearTimeout(pendingRefresh);
      elicitation.close();
      for (const provider of authorizations.values()) provider.cancel();
    },
  };
}

export type ExtensionRuntime = ReturnType<typeof extensionRuntime>;

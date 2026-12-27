import { composerDrafts, writeComposerDraft } from "../composer/drafts.svelte";
import { callbackPort, openSignInPort } from "../computers/sign-in-port";
import { computers } from "../computers/store.svelte";
import { onAgentEvent, openExternal, requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import type { AgentEvent } from "../types";
import { focusComposer } from "../ui-polish";
import type {
  ElicitationValue,
  ExtensionContext,
  McpStatus,
  SkillMetadata,
} from "./extension-types";

type Response = Extract<AgentEvent, { type: "response" }>;

class ExtensionStore {
  mcp = $state<McpStatus | null>(null);
  skills = $state<SkillMetadata[]>([]);
  busy = $state(false);
  error = $state("");
  resource = $state<{ name: string; path: string; text: string; truncated: boolean } | null>(null);
  async previewSkill(name: string, path: string): Promise<void> {
    this.error = "";
    try {
      const response = await requestAgent<Response>({ type: "skills.resource", name, path });
      this.resource = response.resource ?? null;
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    }
  }
  /** Counts changes, so a status asked before one never overwrites what came after it. */
  #revision = 0;
  /** Servers the person just connected: the sign-in page opens as soon as one asks for it. */
  #signInOnAsk = new Set<string>();
  /** Closes the port opened here for a sign-in that waits on another computer. */
  #signInPorts = new Map<string, () => Promise<unknown>>();

  get mcpPending(): boolean {
    return Boolean(
      this.mcp?.servers.some((server) => server.state === "connecting") ||
        this.mcp?.authorizations.some((entry) => entry.state === "pending"),
    );
  }

  signInWhenAsked(id: string): void {
    this.#signInOnAsk.add(id);
    if (this.mcp) this.#apply(this.mcp);
  }

  #apply(mcp: McpStatus): void {
    this.mcp = mcp;
    for (const [id, close] of this.#signInPorts) {
      if (mcp.authorizations.some((entry) => entry.server === id && entry.state === "pending"))
        continue;
      this.#signInPorts.delete(id);
      // A computer that went away has closed it already.
      void close().catch(() => undefined);
    }
    for (const id of this.#signInOnAsk) {
      const server = mcp.servers.find((entry) => entry.id === id);
      if (server?.problem?.kind === "sign_in") {
        this.#signInOnAsk.delete(id);
        void this.authorize(id);
      } else if (server?.state === "ready") this.#signInOnAsk.delete(id);
    }
  }

  async refresh(): Promise<void> {
    const revision = this.#revision;
    try {
      const response = await requestAgent<Response>({ type: "mcp.status" });
      if (response.mcp && revision === this.#revision) this.#apply(response.mcp);
    } catch (error) {
      this.error = String(error instanceof Error ? error.message : error);
    }
  }

  async mcpRequest(
    command: Parameters<typeof requestAgent>[0],
    timeoutMs?: number,
  ): Promise<Response> {
    this.#revision += 1;
    const response = await requestAgent<Response>(command, timeoutMs);
    if (response.mcp) {
      this.#revision += 1;
      this.#apply(response.mcp);
    }
    return response;
  }

  async loadSkills(reload = false): Promise<void> {
    this.busy = true;
    this.error = "";
    try {
      const response = await requestAgent<Response>({
        type: reload ? "skills.reload" : "skills.list",
      });
      if (response.skills) this.skills = response.skills;
    } catch (error) {
      this.error = String(error instanceof Error ? error.message : error);
    } finally {
      this.busy = false;
    }
  }
  async authorize(id: string): Promise<void> {
    this.error = "";
    try {
      const response = await this.mcpRequest({ type: "mcp.oauth.start", id });
      if (response.authorization?.error) this.error = response.authorization.error;
      const url = response.authorization?.url;
      if (url && (await this.#reachCallback(id, url))) await openExternal(url);
      await this.refresh();
    } catch (error) {
      this.error = String(error instanceof Error ? error.message : error);
    }
  }
  /** Makes the address that the sign-in returns to reach the computer of the project. */
  async #reachCallback(server: string, url: string): Promise<boolean> {
    const computer = computers.find(computers.front().location);
    const port = computer && callbackPort(url);
    if (!computer || !port) return true;
    const close = await openSignInPort(computer.id, port);
    if (close) this.#signInPorts.set(server, close);
    else
      this.error = t("Port {0} is taken on this computer, so the sign-in cannot come back", [port]);
    return Boolean(close);
  }
  async answer(
    id: string,
    action: "accept" | "decline" | "cancel",
    content?: Record<string, ElicitationValue>,
  ): Promise<void> {
    this.error = "";
    try {
      await requestAgent<Response>({
        type: "mcp.elicitation.respond",
        id,
        response: { action, ...(content ? { content } : {}) },
      });
      await this.refresh();
    } catch (error) {
      this.error = String(error instanceof Error ? error.message : error);
    }
  }
  async context(
    server: string,
    source: { uri: string } | { name: string; args?: Record<string, string> },
  ): Promise<void> {
    this.error = "";
    try {
      const response = await requestAgent<Response>(
        "uri" in source
          ? { type: "mcp.resource", server, uri: source.uri }
          : { type: "mcp.prompt", server, ...source },
      );
      if (!response.attachedContext) throw new Error(t("The server returned no context"));
      this.attach(response.attachedContext);
    } catch (error) {
      this.error = String(error instanceof Error ? error.message : error);
    }
  }
  attach(context: ExtensionContext): void {
    const existing = composerDrafts.values[composerDrafts.task] ?? "";
    writeComposerDraft(`${existing}${existing ? "\n\n" : ""}${context.text}`);
    composerDrafts.insertion += 1;
    focusComposer();
  }
}

export const extensions = new ExtensionStore();

export function watchExtensions(): () => void {
  let pending = false;
  let disposed = false;
  let last = 0;
  const refresh = async () => {
    if (pending || disposed || document.hidden) return;
    pending = true;
    last = Date.now();
    await extensions.refresh();
    pending = false;
  };
  const stop = onAgentEvent((event) => {
    if (event.type === "status" || event.type === "session.started") void refresh();
    if (event.type === "mcp.link")
      void import("../mcp/servers.svelte").then(({ openMcpAdd }) => openMcpAdd(event.text));
  });
  // Every half second while something is connecting or signing in, else every two seconds.
  const timer = setInterval(() => {
    if (Date.now() - last >= (extensions.mcpPending ? 450 : 1950)) void refresh();
  }, 500);
  void refresh();
  return () => {
    disposed = true;
    stop();
    clearInterval(timer);
  };
}

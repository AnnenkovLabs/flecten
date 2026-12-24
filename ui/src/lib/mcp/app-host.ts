import type { AppBridge } from "@modelcontextprotocol/ext-apps/app-bridge";
import type { McpAppMeta, McpServerView, McpToolView } from "../../../../shared/mcp";
import { blockText, contextText, safeUrl } from "./app-values";

/** What a widget may do, and what it needs the person for. */

type CallResult = Parameters<AppBridge["sendToolResult"]>[0];
type ResourceResult = Awaited<ReturnType<NonNullable<AppBridge["onreadresource"]>>>;
type Context = NonNullable<ConstructorParameters<typeof AppBridge>[3]>["hostContext"];
export type DisplayMode = "inline" | "fullscreen";

export type Ask =
  | { kind: "call"; tool: string; title: string; args: unknown }
  | { kind: "link"; url: string; host: string };
/** `always` lasts for this chat. */
export type Answer = "once" | "always" | "refuse";

/** What the person has allowed for this chat and this server. */
export interface Grant {
  tools: Set<string>;
  hosts: Set<string>;
}

export function callRule(tool: McpToolView | undefined, grant: Grant): "allow" | "ask" | "refuse" {
  if (!tool || tool.access === "off") return "refuse";
  if (tool.access === "allow" || grant.tools.has(tool.name)) return "allow";
  // App-only tools are the widget's own plumbing to its server, and read-only tools change nothing.
  // Where the agent calls this tool without a question, its widget does too.
  const quiet = tool.readOnly === true || tool.appOnly === true || tool.free === true;
  return tool.access === "default" && quiet && tool.destructive !== true ? "allow" : "ask";
}

const MAX_WAITING = 8;

/** One question at a time under the widget. A widget that is gone is refused. */
export function askQueue(show: (ask: Ask | undefined) => void) {
  const waiting: { ask: Ask; resolve: (answer: Answer) => void }[] = [];
  let closed = false;
  return {
    ask(ask: Ask): Promise<Answer> {
      if (closed || waiting.length >= MAX_WAITING) return Promise.resolve("refuse");
      return new Promise((resolve) => {
        if (waiting.push({ ask, resolve }) === 1) show(ask);
      });
    },
    answer(answer: Answer): void {
      waiting.shift()?.resolve(answer);
      show(waiting[0]?.ask);
    },
    close(): void {
      closed = true;
      for (const entry of waiting.splice(0)) entry.resolve("refuse");
      show(undefined);
    },
  };
}

export interface WidgetHost {
  server(): McpServerView | undefined;
  grant(): Grant;
  ask(ask: Ask): Promise<Answer>;
  call(tool: string, args: unknown): Promise<unknown>;
  read(uri: string): Promise<unknown>;
  open(url: string): Promise<void>;
  draft(text: string): void;
  context(text: string): Promise<void>;
  save(name: string, data: Blob): void;
  display(mode: DisplayMode | "pip"): DisplayMode;
  keep(state: Record<string, unknown> | null): void;
}

const MAX_DOWNLOAD = 20 * 1024 * 1024;
const REFUSED = { isError: true };

export async function callTool(host: WidgetHost, name: string, args: unknown): Promise<unknown> {
  const tool = host.server()?.tools.find((entry) => entry.name === name);
  const rule = callRule(tool, host.grant());
  if (rule === "refuse" || !tool)
    throw new Error(`The tool "${name}" is not available to this widget`);
  if (rule === "ask") {
    const answer = await host.ask({ kind: "call", tool: name, title: tool.title, args });
    if (answer === "refuse") throw new Error("The person refused the call");
    if (answer === "always") host.grant().tools.add(name);
  }
  return host.call(name, args ?? {});
}

export async function openLink(host: WidgetHost, raw: string) {
  const url = safeUrl(raw);
  if (!url) return REFUSED;
  if (!host.grant().hosts.has(url.host)) {
    const answer = await host.ask({ kind: "link", url: url.href, host: url.host });
    if (answer === "refuse") return REFUSED;
    if (answer === "always") host.grant().hosts.add(url.host);
  }
  try {
    await host.open(url.href);
    return {};
  } catch {
    return REFUSED;
  }
}

type Downloads = Parameters<NonNullable<AppBridge["ondownloadfile"]>>[0]["contents"];

export function download(host: WidgetHost, contents: Downloads) {
  const files: { name: string; data: Blob }[] = [];
  for (const item of contents) {
    if (item.type !== "resource") return REFUSED;
    const { resource } = item;
    const name = resource.uri.split("/").filter(Boolean).at(-1) ?? "download";
    const type = resource.mimeType ?? "application/octet-stream";
    let data: Blob;
    if ("text" in resource) data = new Blob([resource.text], { type });
    else {
      if (resource.blob.length * 0.75 > MAX_DOWNLOAD) return REFUSED;
      data = new Blob([Uint8Array.from(atob(resource.blob), (char) => char.charCodeAt(0))], {
        type,
      });
    }
    if (data.size > MAX_DOWNLOAD) return REFUSED;
    files.push({ name, data });
  }
  for (const file of files) host.save(file.name, file.data);
  return {};
}

/** The bridge code is loaded only for chats that show a widget. */
export async function connectWidget(
  target: Window,
  host: WidgetHost,
  options: { version: string; context: Context; meta: Pick<McpAppMeta, "csp" | "permissions"> },
): Promise<AppBridge> {
  const { AppBridge, PostMessageTransport } = await import(
    "@modelcontextprotocol/ext-apps/app-bridge"
  );
  const { csp, permissions } = options.meta;
  const bridge = new AppBridge(
    null,
    { name: "flecten", version: options.version },
    {
      openLinks: {},
      downloadFile: {},
      serverTools: {},
      serverResources: {},
      logging: {},
      message: { text: {} },
      updateModelContext: { text: {}, structuredContent: {} },
      viewState: { maxBytes: 256 * 1024 },
      sandbox: {
        ...(csp ? { csp: csp as { connectDomains?: string[] } } : {}),
        ...(permissions?.clipboardWrite ? { permissions: { clipboardWrite: {} } } : {}),
      },
    },
    { ...(options.context ? { hostContext: options.context } : {}) },
  );
  bridge.oncalltool = async (params) =>
    (await callTool(host, params.name, params.arguments)) as CallResult;
  bridge.onreadresource = async (params) => (await host.read(params.uri)) as ResourceResult;
  bridge.onopenlink = async (params) => openLink(host, params.url);
  bridge.ondownloadfile = async (params) => download(host, params.contents);
  bridge.onmessage = async (params) => {
    const text = blockText(params.content);
    if (!text) return REFUSED;
    host.draft(text);
    return {};
  };
  bridge.onupdatemodelcontext = async (params) => {
    await host.context(contextText(params.content, params.structuredContent));
    return {};
  };
  bridge.onrequestdisplaymode = async (params) => ({ mode: host.display(params.mode) });
  bridge.onsetviewstate = async (params) => {
    host.keep(params.state);
    return {};
  };
  await bridge.connect(new PostMessageTransport(target, target));
  return bridge;
}

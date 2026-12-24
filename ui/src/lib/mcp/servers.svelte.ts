import type { McpAccess, McpServerView } from "../../../../shared/mcp";
import { openExternal } from "../desktop";
import { extensions } from "../settings/extensions.svelte";
import { settings } from "../settings.svelte";
import { add } from "./add.svelte";
import { type Place, place, restore } from "./place";
import type { Fix, Focus } from "./problems";

export type Route =
  { view: "list" } | { view: "add" } | { view: "server"; id: string; focus?: Focus | undefined };

class McpNav {
  route = $state<Route>({ view: "list" });
  #list: Place = { key: undefined, scroll: 0 };

  go(route: Route): void {
    if (this.route.view === "list") this.#list = place();
    this.route = route;
  }

  /** Goes back one view. False when there is nothing to leave, so Escape closes Settings. */
  back(): boolean {
    if (add.picked) {
      const saved = add.picked.place;
      add.picked = null;
      restore(saved);
      return true;
    }
    if (this.route.view === "list" && !add.text && !add.drafts.length && !add.queue.length)
      return false;
    this.route = { view: "list" };
    add.reset();
    restore(this.#list);
    return true;
  }

  reset(): void {
    this.route = { view: "list" };
    add.reset();
  }
}

export const nav = new McpNav();

function show(): void {
  if (settings.open) settings.requestedSection = "mcp";
  else void settings.openPanel("mcp");
}

/** Deep link: opens "Add a server" with the field filled. It never connects by itself. */
export function openMcpAdd(text: string): void {
  add.reset();
  nav.go({ view: "add" });
  add.setText(text);
  show();
}

export const waitingSignIn = (id: string): boolean =>
  extensions.mcp?.authorizations.some(
    (entry) => entry.server === id && entry.state === "pending",
  ) ?? false;

/** Runs one action and returns the message of what went wrong, or "". */
export async function attempt(
  command: Parameters<typeof extensions.mcpRequest>[0],
): Promise<string> {
  try {
    await extensions.mcpRequest(command, 180_000);
    return "";
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
}

export async function runFix(server: McpServerView, fix: Fix): Promise<void> {
  if (fix.kind === "sign-in") return extensions.authorize(server.id);
  if (fix.kind === "open") return nav.go({ view: "server", id: server.id, focus: fix.focus });
  if (fix.kind === "link") return openExternal(fix.url);
  const type = fix.kind === "cancel" ? "mcp.oauth.cancel" : "mcp.reconnect";
  extensions.error = await attempt({ type, id: server.id });
}

/** Permission rules live in the settings too: an unchanged dialog reloads them, or a later save would drop them. */
async function reloadRules(): Promise<void> {
  if (!settings.dirty) await settings.load();
}

export async function setEnabled(server: McpServerView, enabled: boolean): Promise<void> {
  server.enabled = enabled;
  extensions.error = await attempt({ type: "mcp.edit", id: server.id, edit: { enabled } });
}

export async function setAccess(
  server: McpServerView,
  tools: string[],
  access: McpAccess,
): Promise<void> {
  for (const tool of server.tools) if (tools.includes(tool.name)) tool.access = access;
  extensions.error = await attempt({ type: "mcp.access", id: server.id, tools, access });
  await reloadRules();
}

export async function removeServer(id: string): Promise<void> {
  extensions.error = await attempt({ type: "mcp.remove", id });
  if (extensions.error) return;
  nav.reset();
  await reloadRules();
}

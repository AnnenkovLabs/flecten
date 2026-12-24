import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { BrowserCommandSchema, type BrowserEvent } from "../../shared/browser";
import { BrowserLibraryCommandSchema } from "../../shared/browser-library";
import { productEnv } from "../../shared/environment.cjs";
import { browserCommand } from "../browser/command";
import { libraryCommand } from "../browser/library";
import { openVault } from "../browser/logins";
import { BrowserService } from "../browser/service";
import { browserTools } from "../tools/browser";
import type { AgentHost } from "./agent/host";
import type { CommandInput } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

/** The agent browser of one runtime, and what the person's window may do with it. */

/** Browsers and saved logins belong to the person, so never to a project folder. */
function dataFolder(): string {
  const config = productEnv("CONFIG")?.trim();
  const base =
    productEnv("PROFILE")?.trim() || (config ? dirname(config) : join(homedir(), ".flecten"));
  return join(base, "browser");
}

export function appBrowser(project: string) {
  const folder = dataFolder();
  const listeners = new Set<(event: BrowserEvent) => void>();
  const service = new BrowserService({
    vault: openVault(folder),
    installDir: folder,
    project,
    emit: (event) => {
      for (const listener of listeners) listener(event);
    },
  });
  return {
    tools: browserTools(service),
    subscribe(listener: (event: BrowserEvent) => void): void {
      listeners.add(listener);
    },
    command: (input: unknown) => browserCommand(service, BrowserCommandSchema.parse(input)),
    library: (input: unknown) => libraryCommand(service, BrowserLibraryCommandSchema.parse(input)),
    closeSession: (sessionId: string) => service.closeSession(sessionId),
    dispose: () => service.dispose(),
  };
}

export type AppBrowser = ReturnType<typeof appBrowser>;

/**
 * Sends browser events to the window. A new request to the person also goes out like a
 * `notify_user`, to the desktop and paired phones.
 */
export function relayBrowser(
  browser: AppBrowser,
  host: AgentHost,
  send: (event: BrowserEvent) => void,
): void {
  const told = new Set<string>();
  browser.subscribe((event) => {
    send(event);
    const request = event.kind === "state" ? event.state.handoff : undefined;
    if (event.kind !== "state" || !request || told.has(request.id)) return;
    told.add(request.id);
    const { text, site } = request;
    const message = site ? `${text} (${site})` : text;
    const action = { kind: "notify" as const, title: text, message };
    // No window to show it is no failure: the card waits in the chat.
    void host.ui(event.state.sessionId, action, AbortSignal.timeout(10_000)).catch(() => undefined);
  });
}

export const BROWSER_COMMANDS = ["browser", "browser.library"] as const;
export type BrowserCommandType = (typeof BROWSER_COMMANDS)[number];

export function browserHandlers(app: AppService): Record<BrowserCommandType, Handler> {
  return {
    browser: async (command: CommandInput) => {
      const browser = await app.browser.command(command);
      return command.noReply === true ? undefined : { browser };
    },
    "browser.library": async (command: CommandInput) => ({
      library: await app.browser.library(command),
    }),
  };
}
